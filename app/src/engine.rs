//! Hosts the Lua rules engine (the same engine the Tabletop Simulator table
//! uses) inside the app. Card scripts and rules stay in Lua, like YGOPro's
//! card scripts; Rust drives it through app/lua/bridge.lua with JSON.
use crate::model::*;
use anyhow::{Context, Result, anyhow};
use include_dir::{Dir, include_dir};
use mlua::serde::SerializeOptions;
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};

static ENGINE_SRC: Dir = include_dir!("$CARGO_MANIFEST_DIR/../src");
static APP_LUA: Dir = include_dir!("$CARGO_MANIFEST_DIR/lua");

pub struct Engine {
    lua: Lua,
    bridge: Table,
}

fn module_name(path: &str) -> Option<String> {
    let p = path.strip_suffix(".lua")?;
    let p = p.replace(['/', '\\'], ".");
    Some(p.strip_suffix(".init").map(str::to_string).unwrap_or(p))
}

fn preload_dir(lua: &Lua, preload: &Table, dir: &Dir) -> Result<()> {
    for f in dir.files() {
        let path = f.path().to_string_lossy().to_string();
        if path.starts_with("tts") {
            continue;
        }
        if let (Some(name), Some(src)) = (module_name(&path), f.contents_utf8()) {
            let func = lua
                .load(src)
                .set_name(format!("@{path}"))
                .into_function()
                .map_err(|e| anyhow!("{path}: {e}"))?;
            preload.set(name, func).map_err(lerr)?;
        }
    }
    for d in dir.dirs() {
        preload_dir(lua, preload, d)?;
    }
    Ok(())
}

fn lerr(e: mlua::Error) -> anyhow::Error {
    anyhow!("{e}")
}

impl Engine {
    pub fn new() -> Result<Self> {
        let lua = Lua::new();
        let package: Table = lua.globals().get("package").map_err(lerr)?;
        let preload: Table = package.get("preload").map_err(lerr)?;
        preload_dir(&lua, &preload, &ENGINE_SRC)?;
        preload_dir(&lua, &preload, &APP_LUA)?;
        let require: Function = lua.globals().get("require").map_err(lerr)?;
        let bridge: Table = require.call("bridge").map_err(lerr).context("loading the rules engine")?;
        Ok(Self { lua, bridge })
    }

    fn opts() -> SerializeOptions {
        SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false)
            .set_array_metatable(false)
    }

    fn to_lua<T: serde::Serialize>(&self, v: &T) -> Result<Value> {
        self.lua.to_value_with(v, Self::opts()).map_err(lerr)
    }

    fn call_json<T: serde::de::DeserializeOwned>(&self, f: &str, args: impl mlua::IntoLuaMulti) -> Result<T> {
        let func: Function = self.bridge.get(f).map_err(lerr)?;
        let s: String = func.call(args).map_err(lerr).with_context(|| format!("engine call {f}"))?;
        serde_json::from_str(&s).with_context(|| format!("decoding {f}"))
    }

    pub fn cards(&self) -> Result<Vec<CardDef>> {
        self.call_json("cards", ())
    }

    pub fn presets(&self) -> Result<Vec<Preset>> {
        self.call_json("presets", ())
    }

    pub fn validate(&self, deck: &Deck, format: &str) -> Vec<String> {
        let v = match self.to_lua(deck) {
            Ok(v) => v,
            Err(e) => return vec![e.to_string()],
        };
        self.call_json::<Vec<String>>("validate", (v, format.to_string()))
            .unwrap_or_else(|e| vec![e.to_string()])
    }

    pub fn parse(&self, text: &str) -> Result<(Deck, Vec<String>)> {
        #[derive(serde::Deserialize)]
        struct P {
            deck: Deck,
            #[serde(default)]
            errors: Vec<String>,
        }
        let p: P = self.call_json("parse", text.to_string())?;
        Ok((p.deck, p.errors))
    }

    /// add card definitions (scraped from the official site, or sent by a
    /// network opponent). Abilities are read from their printed text.
    pub fn add_cards(&self, defs: &[CardDef]) -> Result<usize> {
        if defs.is_empty() {
            return Ok(0);
        }
        let v = self.to_lua(&defs.to_vec())?;
        let func: Function = self.bridge.get("addCards").map_err(lerr)?;
        func.call::<usize>(v).map_err(lerr)
    }

    pub fn start(&self, format: &str, seed: u64, decks: [(&Deck, &str); 2]) -> Result<State> {
        let cfg = self.lua.create_table().map_err(lerr)?;
        cfg.set("format", format).map_err(lerr)?;
        cfg.set("seed", (seed % 2_000_000_000) as i64).map_err(lerr)?;
        let list = self.lua.create_table().map_err(lerr)?;
        for (i, (deck, player)) in decks.iter().enumerate() {
            let t = match self.to_lua(*deck)? {
                Value::Table(t) => t,
                _ => return Err(anyhow!("bad deck")),
            };
            t.set("deckName", deck.name.clone()).map_err(lerr)?;
            t.set("name", player.to_string()).map_err(lerr)?;
            list.set(i + 1, t).map_err(lerr)?;
        }
        cfg.set("decks", list).map_err(lerr)?;
        self.call_json("start", cfg)
    }

    pub fn step(&self, ans: Option<&Answer>) -> Result<State> {
        let arg = match ans {
            None => Value::Nil,
            Some(a) => {
                let t = self.lua.create_table().map_err(lerr)?;
                for (i, x) in a.ans.iter().enumerate() {
                    t.set(i + 1, *x as i64).map_err(lerr)?;
                }
                if let Some(c) = &a.circle {
                    t.set("circle", c.clone()).map_err(lerr)?;
                }
                Value::Table(t)
            }
        };
        self.call_json("step", arg)
    }

    pub fn bot_answer(&self) -> Option<Answer> {
        self.call_json::<Option<Answer>>("botAnswer", ()).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_game_runs_to_the_end() {
        let e = Engine::new().unwrap();
        let cards = e.cards().unwrap();
        assert!(cards.len() > 30);
        let presets = e.presets().unwrap();
        let d1 = Deck { main: presets[0].main.clone(), ride: presets[0].ride.clone(), g: presets[0].g.clone(), ..Default::default() };
        let d2 = Deck { main: presets[1].main.clone(), ride: presets[1].ride.clone(), g: presets[1].g.clone(), ..Default::default() };
        assert!(e.validate(&d1, &presets[0].format).is_empty(), "{:?}", e.validate(&d1, &presets[0].format));
        let mut s = e.start("standard", 7, [(&d1, "A"), (&d2, "B")]).unwrap();
        let mut n = 0;
        while !s.finished && n < 5000 {
            let a = e.bot_answer();
            s = e.step(a.as_ref()).unwrap();
            n += 1;
        }
        assert!(s.error.is_none(), "{:?}", s.error);
        assert!(s.finished);
        assert!(s.view.winner.is_some());
    }

    #[test]
    fn scraped_cards_compile() {
        let e = Engine::new().unwrap();
        let d = CardDef {
            id: "TEST-001".into(),
            name: "Test Knight".into(),
            grade: Some(2),
            power: Some(10000),
            shield: Some(5000),
            critical: Some(1),
            text: Some("[AUTO](RC):When this unit attacks, this unit gets [Power]+5000 until end of that battle.".into()),
            ..Default::default()
        };
        assert_eq!(e.add_cards(&[d]).unwrap(), 1);
        assert!(e.cards().unwrap().iter().any(|c| c.id == "TEST-001"));
    }
}
