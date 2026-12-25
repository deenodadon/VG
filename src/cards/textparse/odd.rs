//! Wordings only a few cards use.
use super::*;

/// Every unit of that player there.
fn everyone(who: Side, zone: Zone) -> Target { Target::Group { who, zone, filter: CardFilter::default() } }

/// "Perform all of the following according to the circle this unit is on. ・(RC) - ...": a table as plain conditions.
fn tables(t: &str) -> String {
    fn cond_of(s: &str, k: &str) -> Option<String> {
        let (s, k) = (s.trim(), k.trim());
        let l = s.to_lowercase();
        let num = cached(r"(?i)^(\w+)(?: or (more|less|greater))?(?: cards?| attacks?| times?| units?)?$").captures(k).and_then(|c| super::parse_num(&c[1]).map(|n| (n, c.get(2).map(|m| m.as_str().to_lowercase()).unwrap_or_default())));
        let word = |(n, w): (usize, String)| match w.as_str() { "" => format!("{}", n), "less" => format!("{} or less", n), _ => format!("{} or greater", n) };
        Some(match l.as_str() {
            "your bind's cards" if k.to_lowercase().starts_with("unit card with") => format!("your bind has a {}", k[..1].to_lowercase() + &k[1..]),
            "the circle this unit is on" => match k.to_lowercase().as_str() { "(rc)" => "this unit is on (RC)".into(), "(gc)" => "this unit is on (GC)".into(), "(vc)" => "this unit is on (VC)".into(), "front row (rc)" => "this unit is in the front row".into(), "back row (rc)" => "this unit is in the back row".into(), _ => return None },
            "the card names in your soul" if k.starts_with('"') => format!("your soul has {}", k),
            "the arms on your (vc)" => format!("your vanguard is armed with a {}", k),
            "the number of your units" => format!("you have {}", k[..1].to_lowercase() + &k[1..]),
            "your vanguard's card name" if k.starts_with('"') => format!("your vanguard is {}", k),
            "the card name of the card chosen for this cost" if k.to_lowercase().starts_with("card with") => format!("you discarded a {} for this cost", k[..1].to_lowercase() + &k[1..]),
            "this unit's power" => format!("this unit's Power is {}", word(num?)),
            "the grade of the card returned to hand for this cost" => format!("the card you returned for this cost is grade {}", word(num?)),
            "the grade of the unit called by this effect" => { let g = cached(r"(?i)^grade (\d)(?: or (less|greater))?$").captures(k)?; format!("the called unit is grade {}{}", &g[1], g.get(2).map(|m| format!(" or {}", m.as_str())).unwrap_or_default()) }
            "the grade of the card soul-charge by this effect" => format!("the card put into your soul is grade {}", word(num?)),
            _ if l.starts_with("the number of ") => { let (n, w) = num?; format!("the number of {} is {}", &s[14..], if w.is_empty() { n.to_string() } else { format!("{} or {}", n, if w == "less" { "less" } else { "more" }) }) }
            _ => return None,
        })
    }
    let head = cached(r"(?i)\b(?:perform|activate) (?:(?:one|all|either|any) of )?(?:the )?(?:following|effects below|following effects)(?: effects)? according to (the circle this unit is on|your bind's cards|the card names in your soul|the arms on your \(VC\)|the number of your units|your vanguard's card name|the card name of the card chosen for this cost|this unit's power|the grade of the card returned to hand for this cost|the grade of the unit called by this effect|the grade of the card soul-charge by this effect|the number of (?:trigger units? your drive check revealed this turn|cards in your opponent's damage|cards in your hand|different <[^<>\n]+> unlocked this turn|times you played an order with the same card name as this card this turn))[.:]?\s*\n");
    let mut s = t.to_string();
    let mut from = 0;
    while let Some(c) = head.captures_at(&s, from) {
        let (m, about) = (c.get(0).unwrap(), c[1].to_string());
        let rest = &s[m.end()..];
        let mut lines = Vec::new();
        let mut used = 0;
        let mut good = true;
        for l in rest.split_inclusive('\n') {
            let Some(b) = l.trim().strip_prefix(['・', '•']) else { break };
            let k = cached(r#"^\s*((?:"[^"]+"|[^"\-:])+?)\s*[-:]\s*(.+)$"#).captures(b);
            match k.and_then(|k| Some((cond_of(&about, &k[1])?, k[2].to_string()))) { Some((c, x)) => {
                // the condition holds for every sentence of the line
                let said: Vec<String> = super::sentences(&x).iter().map(|s| s.trim()).map(|s| match cached(r"(?i)^if ").find(s) { Some(m) => format!("If {}, and {}", c, &s[m.end()..]), None => format!("If {}, {}", c, s) }).collect();
                lines.push(format!("・{}", said.join(" ")));
            } None => { good = false; break; } }
            used += l.len();
        }
        if !good || lines.is_empty() { from = m.end(); continue; }
        let new = format!("perform all of the following.\n{}\n", lines.join("\n"));
        let (a, b) = (m.start(), m.end() + used);
        from = a + new.len();
        s = format!("{}{}{}", &s[..a], new, &s[b..]);
    }
    s
}

/// "If your drop has ..., and if it has ten or more": "it" is the place named last before.
fn place_named(t: &str) -> String {
    let mut s = t.to_string();
    let mut from = 0;
    while let Some(m) = cached(r"(?i)\bif (it) has \w").find_at(&s, from) {
        let start = s[..m.start()].rfind(['\n', '•', '・']).map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
        let before = &s[start..m.start()];
        let last = cached(r"(?i)\b(your (?:opponent's )?(?:drop|soul|hand|bind|damage|order zone)) has\b").captures_iter(before).last().map(|c| c[1].to_string());
        from = m.end();
        if let Some(w) = last { let at = m.start() + 3; s.replace_range(at..at + 2, &w); from = at + w.len(); }
    }
    s
}

/// Text that has to be brought into one of the usual shapes before it is split into abilities.
pub(super) fn reshape(t: &str) -> String {
    let mut s = tables(&place_named(t));
    for (re, to) in [
        (r"(?i)(\bget grade ?\+\d)\. If you do, bind those cards face up\b", "$1 and bind them face up"),
        (r"(?i)\bif that rear-guard (has|is)\b", "if that unit $1"),
        (r"(?i)\bfor each chosen unit\b", "for each unit chosen"),
        (r"(?i)\bif you chose (two|three|four|five) or more,", "if you chose $1 or more cards,"),
        (r#"(?i)(\bgets? "[^"\n]+") & (")"#, "$1 and $2"),
        (r"(?i)\b(cards?) (?:that is )?a grade less than (that (?:unit|card))\b", "$1 with grade -1 than $2"),
        (r"(?i)\b(look at (?:the top \w+ cards of your deck|\w+ cards from the top of your deck), reveal up to (?:one|two) [^.,\n]*?)( from among them)? (?:and )?put (it|them) into (?:your )?hand\b", "$1 from among them and put $3 into your hand"),
        // an order that is called to (GC), and the ability it has there
        (r#"(?is)(this card can be called to \(GC\) as a trigger unit), (becomes a grade 0/shield ?\d+ guardian), and gets "\[AUTO\]:?(.*)"\.?(\s*)$"#, "$1, and $2.\n[AUTO]:$3$4"),
        (r#"(?is)(this card can be called to \(GC\) as a trigger unit), (becomes a grade 0/shield ?\d+ guardian), and gets "\[CONT\]:?(.*)"\.?(\s*)$"#, "$1, and $2.\n[CONT](GC):$3$4"),
        // two rules in one sentence
        (r"(?i)(\[CONT\]\s*:?\s*)this card cannot be ridden, and (cannot|can) ", "${1}This card cannot be ridden.\n[CONT]:This card $2 "),
        (r"(?i)(\[CONT\]\s*:?\s*)this card cannot be ridden, and if ", "${1}This card cannot be ridden.\n[CONT]:If "),
        // a rule for the player, given without a tag (two are printed with a slip)
        (r#"(?i)(\byou get "all of your vanguards with "[^"]+" in their card names get Power\+\d+/Critical\+\d+\.)$"#, "$1\"."),
        (r"(?i)(, if your damage has five or more cards, choose a card), heal it\b", "$1 from your damage, heal it"),
        (r#"(?i)\byour opponent gets "((?:all|during|if|your|the) [^\[«»\n]+?)\.?"( until end of (?:turn|your opponent's next turn))?([.!,]|$)"#, "your opponent gets \"[CONT]:$1.\"$2$3"),
        (r#"(?i)\byou get "((?:when|at the) (?:[^\[«»\n]|\[heal\])+?)\.?"( until end of (?:this fight|turn|your opponent's next turn))?([.!]|$)"#, "you get \"[AUTO]:$1.\"$2$3"),
        (r#"(?i)\byou get "((?:all|during|if|your|you cannot|the) [^\[«»\n]+?)\.?"( until end of (?:this fight|turn|your opponent's next turn))?([.!]|$)"#, "you get \"[CONT]:$1.\"$2$3"),
        (r"(?m)^\s*Sinastery - ", "[AUTO]«skill Sinastery»:When this unit attacks, "),
        (r"(?i)turn a card from G zone with the same card name as this unit face up", "turn a card with the same card name as this unit from G zone face up"),
        (r"(?i) from your drop( with different grades and (?:a )?total grade less than or equal to the number of cards in your damage)\b", "$1 from your drop"),
        // slips of the pen in front of an ability
        (r"\?(Genesis)\?", "<$1>"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)[{(]\s*(VC|RC|GC|VC/RC|Drop|Hand|Soul)\s*[})]", "$1($2)"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)\[\((VC|RC)\)\]", "$1($2)"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)\(VC/\(RC\)", "$1(VC/RC)"),
        (r"(\((?:VC|RC|VC/RC)\)(?:\[[^\]\n]{1,25}\])*)\]:", "$1:"),
        (r"(:\s*\[(?:Counter|Soul)-Blast \d+\])\] When", "$1 When"),
        (r"\battackｓ\b|\batttacks\b", "attacks"),
        (r"\bWen this unit", "When this unit"),
        (r#"\bwih ""#, "with \""),
        (r"\b(?:is locked) ue to\b", "is locked due to"),
        (r"(?i)\bopponent's opponent's\b", "opponent's"),
        // a name printed on a line of its own
        (r"with\s*\n\s*([A-Z]\w+)\s*\n\s*in its card name", "with \"$1\" in its card name"),
        (r"(?i)\bloses\s*\n\s*(Restraint)\s*\n\s*", "loses \"$1\" "),
        // "it" behind "this unit" is this unit, also where the ability waits for another card
        (r"(?i)(\[Stand\] this unit,(?: and)?) it (gets|attacks)\b", "$1 this unit $2"),
        (r"(?i)(\[Stand\] this unit,(?: and)?) move it ", "$1 move this unit "),
        (r"(?i)\b(bind this unit face up,) call it ", "$1 call this card "),
        (r"(?i)\b(this unit cannot be chosen by your opponent's card effects, and) it gets\b", "$1 this unit gets"),
        (r"(?i)\b(this unit gets power\+\d+ until end of (?:turn|that battle)\. If [^.\n]*?,) it gets\b", "$1 this unit gets"),
        (r"(?i)\b(until end of turn, this unit gets power\+\d+, \[COST\]\[[^.\n]*?\], and) it gets\b", "$1 this unit gets"),
        // the same thing said another way
        (r"(?i)\b(if that attack did not hit, [^.\n]+?),? and (if that attack hit, )", "$1. At the end of that battle, ${2}"),
        (r"(?i)\b(is|are) at \[rest\]", "$1 [Rest]"),
        (r"(?i)\bvanguards and rear-guards are \[rest\]", "vanguard and rear-guards are [Rest]"),
        (r"(?i)\ball units of all fighters are in \[rest\]", "all of fighters' units are [Rest]"),
        (r"(?i)\bthis unit is at \[stand\]", "this unit is [Stand]"),
        (r"(?i)\b(choose (?:up to )?\w+ cards?) from the chosen cards\b", "$1 from among them"),
        (r"(?i)(\blook at the top \w+ cards of your deck, choose up to one unit card with a \w+ icon)(, call it to \(RC\))", "$1 from among them$2"),
        (r"(?i)\[put this unit and (one of your other rear-guards|another rear-guard)( with [^\]]*?)? into (?:your )?soul\]", "[put this unit into your soul & put $1$2 into your soul]"),
        (r"(?i)(\[|& )\[?rest\] this unit and (?:another rear-guard|one of your other rear-guards)\]", "$1[Rest] this unit & [Rest] one of your other rear-guards]"),
        // "this unit gets Power+5000, gets "[AUTO]..., [Stand] this unit," and loses "Twin Drive!!"[Twin Drive!!]"
        (r#"(?i)("«\d+»|"[^"\n]*?)," and loses (")"#, "$1\", and loses $2"),
        (r#"(?i)\b(loses "(?:Twin|Triple) Drive!*) ""#, "$1\""),
        (r#"(?i)(\bthis unit gets [^.\n]*?(?:"[^"\n]*"[^.\n]*?)?), and loses ("(?:Twin|Triple) Drive!*")(?:\[(?:Twin|Triple) Drive!*\])?"#, "$1, and this unit loses $2"),
        (r#"(?i)\byour <Narukami> "Noble" vanguard\b"#, "your <Noble> vanguard"),
        (r"(?i)\bdouble the power of (one of your [^.\n]+?) (until end of turn)\.", "choose $1, and double its power $2."),
        (r"(?i)\bif it is an order card or grade 3 card\b", "if it is a grade 3 card or an order card"),
        // "if the number of cards in your drop is five or more, ..., then, if it is ten or more, ..., then, if it is fifteen or more"
        (r"(?i)\b(if )(the number of cards in your (?:bind|drop|soul|hand) is )(\w+ or more)(.*?, then, )if it is (\w+ or more)", "$1$2$3${4}if $2$5"),
        (r"(?i)\b(if )(the number of cards in your (?:bind|drop|soul|hand) is )(\w+ or more)(.*?, then, )if it is (\w+ or more)", "$1$2$3${4}if $2$5"),
        (r"(?i)\bif the number of your rear-guards is (\w+) or less, or (\w+) or more\b", "if you have $1 or less rear-guards, or you have $2 or more rear-guards"),
        (r"(?i)\ball of the units in your (front|back) row with\b", "all of your $1 row units with"),
        (r"(?i)\b(choose up to \w+ unit cards?) from among them (with grade [^,]+), ", "$1 $2 from among them, "),
        (r"(?i)\b(when (?:this unit|it) attacks(?: a (?:grade \d or greater )?vanguard)?),? (?:while|and is) boosted by (an? [^,\n]+),", "$1, if this unit is boosted by $2,"),
        (r"(?i)\b(when (?:this unit|it) attacks(?: a (?:grade \d or greater )?vanguard)?),? (?:while not boosted|and is not boosted|without being boosted)\b", "$1, if this unit is not boosted"),
        (r"(?i)\bwhen this unit's attack boosted by (an? [^,\n]+?) hits( a vanguard)?,", "When this unit's attack hits$2, if this unit is boosted by $1,"),
        (r"(?i)\bwhen this unit's attack hits while being boosted by (an? [^,\n]+?),", "When this unit's attack hits, if this unit is boosted by $1,"),
        (r"(?i)\bthe number of (?:other )?(grade \d )?(<[^<>\n]+>) vanguards and(?:/or)? rear-guards you have is", "the number of ${1}$2 units you have is"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) you have is (\w+) or (more|less)\b", "if you have $2 or $3 $1"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) your opponent has is (\w+) or (more|less)\b", "if your opponent has $2 or $3 $1"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) you called this turn is (\w+) or more\b", "if you called $2 or more $1 this turn"),
        (r#"(?i)\bcards with ("[^"\n]+") in (?:its|their) card names? on your \(VC\)"#, "vanguards with $1 in their card names"),
        (r"(?i)\byour order zone ha(?:s|ve) (\w+) or more different set orders", "your order zone has $1 or more set orders with different card names"),
        (r"(?i)\bthe attack of your vanguard hit this turn", "your vanguard's attack hit this turn"),
        (r"(?i)\b(at the end of the battle (?:this unit|your [^,.\n]{4,50}?))'s attack did not hit,", "$1 attacked, if the attack did not hit,"),
        (r"(?i)\b(at the end of the battle (?:this unit|your [^,.\n]{4,50}?))'s attack hit( a [^,.\n]{5,40})?,", "$1 attacked$2, if the attack hit,"),
        (r"(?i)\bdue to the effect of (?:this unit's|your) (magia|time leap|rescue|revelation) ability", "due to the effect of a card with the $1 ability"),
        (r"(?i)\bif you have a grade 3 or greater vanguard, and if\b", "if you have a grade 3 or greater vanguard, and"),
        // ("Power Trigger +100 Million", "Power@+100 Million": misprints of over triggers)
        (r"(?i)\bpower(?: Trigger ?|@| )?\+(\d+) million\b", "Power+${1}000000"),
        (r"(?i)\bthat card's card type\b", "that card's type"),
        (r"(?i)\bduring this fight, you get\b", "until end of this fight, you get"),
        (r"(?i)\bwhen your opponent would call(?: cards)?(?: from hand to \(GC\)| to \(GC\) from hand), they can only call grade 0 cards", "your opponent cannot call grade 1 or greater cards from hand to (GC)"),
        (r"(?i)\bsearch your deck for (up to one [^.\n]{3,60}?) from your deck\b", "search your deck for $1"),
        (r"(?i)\bif it isn't,", "if it is not,"),
        (r"\buntiil\b", "until"),
        (r#"(?i)\b(cards?|units?) from your (soul|drop|hand|deck) ((?:not named|other than cards named) "[^"\n]+"|with only <[^<>\n]+> for its clan|with the [\[<]?[A-Za-z ]+[\]>]? ability)"#, "$1 $3 from your $2"),
        (r"(?i)\b(one|two|three|four|five) units in your front row\b", "$1 of your front row units"),
        (r#"(?i)\b(one|two|three|four|five) of your ("[^"\n]+") on \(RC\)"#, "$1 of your rear-guards named $2"),
        (r#"(?i)\bchoose (?:one of|a|an) (?:your )?("[^"\n]+") on (?:your )?\(VC\)([,.])"#, "choose one of your vanguards named $1$2"),
        (r"(?i)\b(one|up to one)((?: grade \d)? (?:<[^<>\n]+> )?)music(,| and| from)", "$1${2}Music card$3"),
        (r"(?i)\bevil decoys?( tokens?)", "Evil Decoy$1"),
        (r"(?i)\bas as \[", "as ["),
        (r"(?i)\bpower ?([+-])(\d)k\b", "Power$1${2}000"),
        (r"(?i)\bsearch for (up to \w+ cards?) from your deck\b", "search your deck for $1"),
        (r"(?i)\bif this unit is hit, it does not retire\b", "this unit does not retire when hit"),
        (r"(?i)(\[cont\][^\n]*?)\bwhen this unit would attack, (?:it|this unit) battles\b", "${1}this unit battles"),
        (r"(?i)\bbattles all of your opponent's (?:units in the front row|front row units)(?: in one attack)?", "battles all of your opponent's front row units"),
        (r"(?i)\bbattles the unit you attacked and all of your opponent's units in that same column in one attack\b", "battles all of your opponent's units in a column"),
        (r"(?-i:\bmusic card)", "Music card"),
        (r#"(?i)\b(cards?|orders?|units?|ability) from your (soul|drop|hand|deck) other than ("[^"\n]+")"#, "$1 other than $3 from your $2"),
        (r"(?i)\b(cards?|orders?|units?) from your (soul|drop|hand|deck) (with (?:a )?different (?:card names?|grades?)(?: from (?:this unit|your vanguard))?)(,| and)", "$1 $3 from your $2$4"),
        (r"(?i)\b(cards?|units?) from among them (with (?:a )?different [^,.\n]+?),", "$1 $2 from among them,"),
        (r"(?i)([,.] (?:if you do, )?)((?:bind|retire) this unit|put this unit into (?:your )?soul) at the end of that (battle|turn)\b", "${1}at the end of that $3, $2"),
        (r"(?i)\bput (?:the )?top card of your deck (?:into|in) your damage face up\b", "put the top card of your deck into your damage"),
        (r"(?i)\btwo rear-guards in your front row\b", "two of your front row rear-guards"),
        (r"(?i)\b(a card) (?:on|in) your damage with the same card name as (?:a unit|the card|a card) on your \(VC\)", "$1 in your damage with the same card name as your vanguard"),
        (r"(?i)\bif you have a face up card in your damage with the same card name as (?:your vanguard|(?:a unit|the card|a card) on your \(VC\))", "if there is a face up card with the same card name as your vanguard in your damage"),
        (r"(?i)\bchoose (?:one of )?your opponent's rear-guards? not attacking or boosting\b", "choose one of your opponent's rear-guards that is not attacking or boosting"),
        (r"(?i)\b(this unit gets [^,.\n]+? for each )unit \[Stand\] by this effect\b", "${1}unit that was [Stand]"),
        (r"(?i)\bput an? orpheus token\b", "put an Orpheus (Male) token"),
        (r"(?i)([,.] )your (units|rear-guards|vanguards) (cannot|get) ", "${1}all of your $2 $3 "),
        // the end of the sentence says when
        (r"(?i)([,.] |^|\n)((?:and |if you do, )?)(retire|bind|put|return|draw|unlock|discard) ((?:[^,.\n«»\[\]]|\[Stand\]){1,60}?) at the end of (?:that |the )?(turn|battle)\b", "${1}${2}at the end of that $5, $3 $4"),
        // cards looked at
        (r"(?i)\bfrom among them (?:that )?you looked(?: at)?\b|\bfrom among them looked at\b", "from among them"),
        (r#"(?i)\b(cards?|units?|orders?) from among them (with "[^"\n]+" in (?:its|their) card names?)(,| and\b)"#, "$1 $2 from among them$3"),
        (r"(?i)\bput (one|two|a card|an? \w+ card) on the bottom of (?:your|the) deck, and put the rest into\b", "choose $1 from among them, put it on the bottom of your deck, and put the rest into"),
        (r"(?i)\bchoose one from among them, put it on the bottom\b", "choose a card from among them, put it on the bottom"),
        (r"(?i)\bput the revealed card on the top or(?: the)? bottom of (?:the|your) deck\b", "put it on the top or bottom of your deck"),
        (r#"(?i)(named "[^"\n]+") (call|reveal|put) (it|them)\b"#, "$1, $2 $3"),
        (r"(?i)\b(discard) (\w+) cards from the top of your deck\b", "$1 the top $2 cards of your deck"),
        (r"(?i)\bwith a different card name as\b", "with a different card name from"),
        (r"(?i)\bfrom your (drop|soul|hand) different from this (?:card|unit)\b", "with a different card name from this card from your $1"),
        (r#"(?i)\bchoose (?:an?|(up to one)) ("[^"\n]+") from your face up damage\b"#, "choose ${1}one face up $2 from your damage"),
        (r#"(?i)\bgets? ("(?:boost|intercept|resist)"),? and grade ?([+-]\d)"#, "gets grade$2 and $1"),
        (r#"(?i)\b(cards?|units?) from your (drop|soul|hand|deck) (with (?:a )?different card names? from your vanguard)(,| and\b)"#, "$1 $3 from your $2$4"),
        // numbers changed later in the text
        (r"(?i)\b(gets?) \+(\d{4,5})( until[^,.\n]*)? instead of\b", "$1 Power+$2$3 instead of"),
        (r"(?i)\binstead of\+(\d)", "instead of +$1"),
        (r"(?i)(\bif [^,.\n]+?), ((?:power|critical|drive|shield)\+\d+(?:/(?:power|critical|drive|shield)\+\d+)*)( until[^,.\n]*)?( instead of [^.\n]*)?\.", "$1, this unit gets $2$3$4."),
        (r"(?i)\bif it is (abyssal dark night|dark night)(?: instead(?: of dark night)?)?,", "if your World is $1,"),
        (r"(?i)\bif you have (\w+) or more arms(?: cards?)? on your \(VC\)", "if your vanguard is [armed] with $1 or more cards"),
        (r"(?i)\b(one|two|up to one|up to two) (?:units|cards) on your \(VC\)", "$1 of your vanguards"),
        (r"(?i)\bfor each card on your \(VC\)", "for each of your vanguards"),
        // players
        (r"(?i)\ball fighters choose one of their (rear-guards|units), and (retires?|binds?|\[?rests?\]?) it\b", "you and your opponent choose one of their $1, and $2 it"),
        (r"(?i)(choose one of their (?:rear-guards|units), and (?:retire|bind))s it\b", "$1 it"),
        (r"(?i)(^|[,.] )you (counter|soul|energy)-charge (\d)", "$1$2-charge $3"),
        (r"(?i)\ball of the rear-guards in your opponent's (front|back) row\b", "all of your opponent's $1 row rear-guards"),
        (r"(?i)\bon the bottom of each player's decks?\b", "on the bottom of the deck"),
        (r"(?i)\b(this unit|that unit|it) cannot \[stand\] during (your|their|your opponent's) next stand phase\b", "$1 does not [Stand] during $2 next stand phase"),
        (r"(?i)\bthat chosen (vanguard|unit|rear-guard) (gets|cannot)\b", "that unit $2"),
        (r"(?i)\bthose chosen (vanguards|units|rear-guards) (get|cannot)\b", "those units $2"),
        (r"(?i)\bget an imaginary gift ?: ?(force|accel|protect), and put that marker on \(VC\)", "get an Imaginary Gift:$1, and put it on your (VC)"),
        (r"(?i)\bif there (?:are|is) no (grade \d (?:or (?:greater|less) )?)?(?:cards?|units?) on your opponent's \(VC/RC\)", "if your opponent has no ${1}units"),
        (r"(?i)\bthe same grade as the unit your opponent retired\b", "the same grade as the retired unit"),
        (r"(?i)\bwith the (\[?\w+\]?) ability or (?:the )?(\[?\w+\]?) ability\b", "with the $1 or $2 ability"),
        (r"(?i)\bgrade (\d) or (\d) (set orders?|normal orders?|units?|cards?|normal units?)\b", "grade $1 or grade $2 $3"),
        (r"(?i)\bto (?:the )?\(RC\) of the same column\b", "to (RC) in the same column"),
        (r"(?i)\ball your (rear-guards|units|vanguards)\b", "all of your $1"),
        (r#"(?i)(\]\s*:?\s*\((?:RC|VC/RC)\):[^\n]*?)this card gets grade ([+-]\d)/power(\+\d+)"#, "${1}this unit gets Power$3 and grade $2"),
        (r"(?i)\bif this unit \[stand\] this turn by (?:a card effect|an effect|a card's effect)\b", "if this unit was [Stand] by an effect this turn"),
        (r"(?i)\bincrease or decrease (this unit's|that unit's|its) power to match (?:the power of )?(?:one of )?your vanguards?(?:'s)?(?: power)?\b", "$1 Power becomes your vanguard's Power"),
        (r"(?i)\bup to a total of (\w+)\b", "up to $1"),
        (r"(?i)\b(with a different card name) as\b", "$1 from"),
        (r"(?i)\bfrom your \(RC\) or (drop|soul|hand)\b", "from your $1 or (RC)"),
        (r"(?i)\bthis unit's power increases or decreases to 5000 greater than that unit's power\b", "this unit's Power becomes 5000 greater than that unit's Power"),
        (r"(?i)\bwas placed on an? \(RC\) with a unit\b", "was placed over your unit"),
        // a pile of cards of its own; a deck has one kind of them
        (r"(?i)\bput (this card|it|them|that card) as (?:your |an? )?(?:automod|regress|astral plane) gauges? face down\b", "put $1 into your gauge"),
        (r"(?i)\bface up as (?:your |an? )?(?:automod|regress|astral plane) gauges?\b", "face up into your gauge"),
        (r"(?i)\b(?:face down )?as (?:your |an? )?(?:automod|regress|astral plane) gauges?\b", "into your gauge"),
        (r"(?i)\byou have an? (?:automod|regress|astral plane) gauge( with [^,\n]{3,60})?,", "you have one or more cards$1 in your gauge,"),
        (r"(?i)\byou have (\w+) or (more|less) (other )?(?:automod|regress|astral plane) gauges?\b", "you have $1 or $2 ${3}cards in your gauge"),
        (r"(?i)\bthis card is an? (?:automod|regress|astral plane|undercover) gauge\b", "this card is in your gauge"),
        (r"(?i)\b(for every \w+) of your (?:automod|regress|astral plane) gauges\b", "$1 cards in your gauge"),
        (r"(?i)\bfor each of your (?:automod|regress|astral plane) gauges\b", "for each card in your gauge"),
        (r#"(?i)\bfor each of your ("[^"\n]+") (?:automod|regress|astral plane) gauges\b"#, "for each card named $1 in your gauge"),
        (r"(?i)\bfrom your (?:automod|regress|astral plane) gauges?\b", "from your gauge"),
        // the rider whose own ability it was
        (r"(?i)\bis placed (?:on \(VC\) )?by the \[(revoldress|d-legion)\] ability\b", "is placed on (VC) by the ability of your card with the $1 ability"),
        (r"(?i)\bthat (?:dominated|chosen) unit\b", "that unit"),
        (r"(?i)\bcards in your G zone with the same card name as this unit\b", "cards with the same card name as this unit in your G zone"),
        (r"(?i)\bPower([+-]\d+) for each of (your|your opponent's) vanguard's grade\b", "Power$1 for each grade of $2 vanguard"),
        (r"(?i)\b(this unit's drive becomes) 0 (until end of that battle)\. (At the end of that battle, \[?stand\]? this unit)\. (If [^.,\n]+,) its drive becomes 1 instead of 0", "this unit cannot be boosted until end of that battle, $1 0 $2. $4 $1 1 $2. $3"),
        (r"(?i)\bgrade 3 or grade 2\b", "grade 2 or grade 3"),
        // small wordings
        (r#"(?i)\b(it|they) gets? "\[CONT\]:?\s*this card can be played from (?:the |your )?(drop|soul)\.?""#, "$1 can be played from $2"),
        (r#"(?i)\b(it|they) gets? "\[CONT\]:?\s*this card can be played from (?:the |your )?(drop|soul), and when it (?:would be|is) (?:played and )?put into (?:your )?drop(?: after (?:being played|play))?, put it on the bottom of (?:the|your) deck instead\.?""#, "$1 can be played from $2 and leaves to the bottom"),
        (r#"(?i)\b(it|they) gets? "\[CONT\]:?\s*this card can be played from (?:the |your )?(drop|soul), and when it (?:would be|is) (?:played and )?put into (?:your )?drop(?: after (?:being played|play))?, bind it instead\.?""#, "$1 can be played from $2 and leaves to bind"),
        (r"(?i)\bcall this (card|unit) to (an open )?\(RC\) as \[?hollowed\]?", "call this $1 to $2(RC), and this unit becomes hollowed"),
        (r"(?i)\bif this unit was boosted by an? ", "if this unit is boosted by a "),
        (r"(?i)\[COST\]\[\[(soul|counter|energy)-blast (\d+) & call\b", "[COST][$1-Blast $2 & call"),
        (r"(?i)\ball units \[?stand\]? by this effect gets?\b", "they get"),
        (r"(?i)(<[^<>\n]+>|rear-guard|unit|card) call it to\b", "$1, call it to"),
        (r"(?i)\bAt the end of the battle, (move this unit|you may pay)\b", "At the end of the battle this unit attacked, $1"),
        (r"(?i)\bat the end of turn,", "at the end of the turn,"),
        (r"(?i)\bif this unit is in \[rest\]", "if this unit is [Rest]"),
        (r"(?i)\bif that attack is attacking a vanguard,", "if a vanguard is being attacked,"),
        (r"(?i)\bhits the vanguard during\b", "hits a vanguard during"),
        (r"(?i)\banother of your rear-guard (with|named)\b", "another of your rear-guards $1"),
        (r"(?i)\bif the number of your opponent's \[?(stand|rest)\]? units is zero\b", "if your opponent has no [$1] units"),
        (r"(?i)\bdiscard (\w+) cards with different (grades|card names) from (?:your )?hand\b", "discard $1 cards from hand with different $2"),
        (r"(?i)\b(if the attack (?:hit|did not hit)) that battle\b", "$1"),
        (r"(?i)\bwhen your rear-guard attacks a vanguard from the back row\b", "When your back row rear-guard attacks a vanguard"),
        (r"(?i)\bif this unit has not become \[?stand\]? (?:during (?:that|this)|this) turn\b", "if this unit did not [Stand] this turn"),
        (r"(?i)\b(at the end of the battle (?:this unit|your [^,.\n]{4,50}?)) attacks\b", "$1 attacked"),
        (r"(?i)\bwhen your opponent places a guardian\b", "When your opponent's guardian is placed"),
        (r"(?i)\[COST\]\[say stand up!? ?(?:the )?vanguard!?\], \[?stand\]? this unit, and this unit gets\b", "you may [Stand] this unit. If you do, this unit gets"),
        (r"(?i)\b(\[(?:CONT|AUTO|ACT)\](?:\((?:VC|RC|GC|VC/RC)\))+) ?(This|When|During|If|At|All)\b", "$1:$2"),
        (r"(?i)\bfor each card in your drop with (<[^<>\n]+>) in its race\b", "for each card with $1 in its race in your drop"),
        (r"(?i)\ball of your (<[^<>\n]+>) and (<[^<>\n]+>) get\b", "all of your $1 or $2 units get"),
        (r"(?i)\b(your (?:\w+ )?token|a (?:[\w']+ )+token) in your order zone\b", "$1 into your order zone"),
        (r"(?i)\breveal the top card of your deck, if there are no cards in your soul with the same card name as the revealed card\b", "reveal the top card of your deck, if your soul does not have a card with the same card name as the revealed card"),
        (r"(?i)\bis (?:in|on) the back row center column\b", "is on your back row center (RC)"),
        (r"(?i)\ball of the original Critical\b", "all of the original Critical"),
        (r"(?i)\[(counter|soul)-blast (\d+)\]-(<[^<>\n]+>)\] ?", "[$1-Blast $2 $3] "),
        (r"(?i)\bat the beginning of the close step of that battle,", "at the end of that battle,"),
        (r"(?i)\bfor the battle this unit attacked, when your opponent\b", "during the battle this unit attacked, when your opponent"),
        (r"(?i)\bwhen your opponent would call cards from (?:their )?hand to \(GC\) for the battles? (this unit attacked), they must call\b", "during the battle $1, when your opponent would call cards from hand to (GC), they must call"),
        (r"(?i)\bgrade (\d) or (?:grade )?(\d) (<[^<>\n]+>), call (it|that card)\b", "$3 with grade $1 or $2, call $4"),
        (r"(?i)\bwhen this unit would attack(?: a vanguard)?( this turn)?, choose (one|two) of your opponent's( front row)? \(RC\), and (?:this unit|it) battles (?:all of the units on the chosen \(RC\) and your opponent's vanguard|your opponent's vanguard and all of the units on the chosen \(RC\))", "this unit battles your opponent's vanguard and the units on $2 chosen$3 (RC)"),
        (r"(?i)\bwhen this unit would attack a rear-guard, (?:it|this unit) battles all of your opponent's (?:units|rear-guards) in the same column(?: as that unit)?", "this unit battles all of your opponent's units in the same column as the rear-guard it attacks"),
        (r"(?i)\bwhen this unit would attack this turn, (?:it|this unit) battles ([^.\n]+)", "until end of turn, this unit battles $1"),
        (r"(?i)\bwhen this unit would attack, (?:it|this unit) battles all\b", "this unit battles all"),
        (r"(?i)\bthis unit (?:will be|is) (?:also )?regarded as a unit with the same card name(?: as that unit)? until\b", "this unit also gets the card name of that unit until"),
        (r"(?i)\bthat unit will also be regarded as a unit with the same card name as this unit until\b", "that unit also gets the card name of this unit until"),
        (r"(?i)\baccording to the total number of\b", "according to the number of"),
        (r"(?i)\baccording to the number of cards put\b", "according to the number of cards you put with this effect"),
        (r"(?i)\baccording to the number of your opponent's rear-guards \n?", "according to the number of your opponent's rear-guards.\n"),
        (r"(?i)\bactivate all of the effects below\b", "perform all of the following"),
        (r"(?i)(:|^|\n)(?:You get|It gets|Gain|This unit gets) all of the (?:effects below|following) according to", "${1}This unit gets all of the following according to"),
        (r"(?i)\b(your opponent|they) would call (?:a card |a guardian |guardians |units |cards )?(?:to \(GC\) from (?:their )?hand|from (?:their )?hand(?: to \(GC\))?)", "$1 would call cards from hand to (GC)"),
        (r"(?i)\bto \(GC\)(,? during this turn| this turn), (?:they|he or she) must call (\w+) or more\b", "to (GC), they must call $2 or more until end of turn"),
        (r"(?i)\b(?:they|he or she) must call two more at the same time\b", "they must call two or more at the same time"),
        (r"(?i)\buntil end of turn, when your opponent would call cards from hand to \(GC\) (?:for|during) the battle your vanguard attacked, (?:they|he or she) must call (\w+) or more(?: cards)? at the same time\.", "choose one of your vanguards, and until end of turn, it gets \"[CONT](VC):During the battle this unit attacked, when your opponent would call cards from hand to (GC), they must call $1 or more at the same time.\"."),
        (r"(?i)\b(is an? )(<[^<>\n]+>|card) with grade (\d) or (\d)\b", "${1}grade $3 or grade $4 $2"),
        (r"(?i)\b(choose one of your vanguards), until end of turn, (it gets critical\+1), and if your damage(?: zone)? has five or more cards, all of your units get power\+10000!", "$1, and $2 until end of turn. If your damage has five or more cards, all of your units get Power+10000 until end of turn."),
        (r"(?i)\bif the number of ([^,.\n]+?) is (\w+) or more, (until end of turn, )([^.\n]+?), then, if (?:it|the number of [^,.\n]+?) is (\w+) or more, ", "if the number of $1 is $2 or more, $3$4. If the number of $1 is $5 or more, $3"),
        (r"(?i)\bif the number of ([^,.\n]+?) is (\w+) or more, ([^.\n]+?), then, if (?:it|the number of [^,.\n]+?) is (\w+) or more, ", "if the number of $1 is $2 or more, $3. If the number of $1 is $4 or more, "),
        (r"(?i)\bchoose an? ([^.\n]*?) from your ride deck, and you may reveal it\b", "choose up to one $1 from your ride deck, and reveal it"),
        (r"(?i)\btop card of the deck\b", "top card of your deck"),
        (r"(?i)\bdiscard the (\w+) cards from the top of your deck\b", "discard the top $1 cards of your deck"),
        (r"(?i)(, |, and |\. )you (counter|soul|energy)-charge (\d)", "$1$2-charge $3"),
        (r#"(?i)"\[CONT\](?:\(RC\)|\(GC\)|\(RC/GC\)|/)*:?resist\.?""#, "\"Resist\""),
        (r"(?i)\byour opponent can only call trigger units from their hand until\b", "your opponent cannot call normal units from hand to (GC) until"),
        (r"(?i)\bsearch your deck and drop for up to one ([^,.\n]+?) card each, call them to \(RC\)", "search your deck for up to one $1 card, call it to (RC), choose up to one $1 card from your drop, call it to (RC)"),
        (r"(?i)\bthis unit gets the (original )?power of that unit until\b", "increase this unit's Power by that unit's ${1}Power until"),
        (r"(?i)\bincrease (its|that unit's|this unit's) power by this unit's power until\b", "add this unit's Power to $1 Power until"),
        (r"(?i)(\((?:RC|VC|VC/RC)\)):? ?this (?:card|unit) gets grade ?([+-]\d)/power(\+\d+)", "${1}:this unit gets Power$3 and grade $2"),
        (r"(?i)(\(RC\)(?:/\(GC\))?:?[^.\n]*?, )this (?:card|unit) gets grade ?([+-]\d)/power(\+\d+)", "${1}this unit gets Power$3 and grade $2"),
        (r"(?i)(\(RC\)[^.\n]*?, )this (?:card|unit) gets power(\+\d+)/grade ?([+-]\d)", "${1}this unit gets Power$2 and grade $3"),
        (r"(?i)\bif that card is (.+? grade \d) or (grade \d)\b", "if that card is $1 or $2"),
        (r"(?i)\bis an? grade (\d) or grade (\d) (<[^<>\n]+>)", "is a grade $1 or $2 $3"),
        (r"(?i)\bfor each of your force markers\b", "for each of your Force markers"),
        (r"(?i)(\(RC\))this unit cannot be moved", "$1:This unit cannot be moved"),
        // "this card gets grade +1/Power+5000" in several places: the grade everywhere, the number on the field
        (r"(?i)\[CONT\](:?(?:\(?(?:RC|GC|Hand|Soul|Deck|Drop|Trigger Zone)\)?/?)*\(?RC\)?(?:/?\(?(?:GC|Hand|Soul|Deck|Drop|Trigger Zone)\)?)*/?:)([^\n]*?)(?:this card|this unit) gets (?:grade ?([+-]\d)/(power|shield)(\+\d+)|power(\+\d+)/grade ?([+-]\d)|power(\+\d+) and grade ?([+-]\d))\.?", "[CONT]${1}${2}this card gets grade ${3}${7}${9}.\n[CONT](RC):${2}this unit gets Power${5}${6}${8}."),
        (r"(?i)(choose up to one [^.\n]*? from among them(?:,| and) reveal it and put it into (?:your )?hand), or (choose up to one [^.\n]*? from among them)(?:,| and)? (call it to \(RC\)|reveal it and put it into (?:your )?hand)(?:,? and |\. ?)(put the rest|shuffle)", "$1. If you did not put a card into hand, $2, $3. $4"),
        (r"(?i)\[turn this card from face up to face down\]", "[Turn this card face down]"),
        (r"(?i)\[discard this card from hand\]", "[Discard this card]"),
        (r"(?i)\[Rest\] this card\]", "[Rest] this unit]"),
        (r"(?i)\bput this card in the order zone\]", "put this card into the order zone]"),
        (r"(?i)\bput this unit in the damage\]", "put this unit into your damage]"),
        (r"(?i)\bput this (card|unit) into your damage face up\]", "put this $1 into your damage]"),
        (r"(?i)\[put this card on the bottom of your deck from your drop\]", "[Put this card on the bottom of your deck]"),
        (r#"(?i)\[choose this unit and (an? "[^"\n]+" on your \(RC\)|another of your rear-guards(?: with "[^"\n]+" in its card name)?), and put them into your soul\]"#, "[Put this unit into your soul & choose $1, and put it into your soul]"),
        (r"(?i)\[?(\[[^\[\]\n]*?& )\[?Rest\] this (?:unit|card)\]", "$1[Rest] this unit]"),
        (r"(?i)(\[(?:soul|counter)-blast [^\]\n]*\] (?:When|At) [^.\n]*?, )you may (choose|reveal|search|look)\b", "$1you may pay the cost. If you do, $2"),
        (r"(?i)\bif you called this card\b", "if you called a card"),
        (r"(?i)\bif you \[stand\] (two|three) or more, ", "if you [Stand] $1 or more units, "),
        (r"(?i)\bif this unit is attacking from back row center\b", "if this unit is on your back row center (RC)"),
        (r"(?i)\bwhen the attack of the unit this unit boosted hits\b", "When the attack this unit boosted hits"),
        (r"(?i)\bis placed by the ability of this unit,", "is placed by this unit's ability,"),
        (r"(?i)\bget (this unit's card name) until\b", "gets $1 until"),
        (r"(?i)\bthis unit gets ((?:power|critical|shield|drive)\+\d+) during your turn\.", "during your turn, this unit gets $1."),
        (r"(?i)\bbattles all of the units in one of your opponent's columns", "battles all of your opponent's units in a column"),
        (r"(?i)\bcan attack your opponent's back row units", "can attack your opponent's back row rear-guards"),
        (r"(?i)\boriginal (critical|shield|power) of (all of your grade 1 rear-guards) becomes? (\d+)", "$2's original $1 becomes $3"),
        (r"(?i)\bthe (all of [^.\n]*?'s original)", "$1"),
        (r"(?i)\ball of this card's outerdress\b", "all of this unit's outerDress"),
        (r"(?i)\bfor every two cards in your damage, and bind them", "for every two cards in your damage, and bind it"),
        (r"(?i)\bcall this card to \(RC\), choose a card from your opponent's drop for every two cards in your damage, and bind it", "call this card to (RC), choose up to the number of cards from your opponent's drop as the number of cards in your damage divided by two, and bind them"),
        (r"(?i)\breturn all units with the same name as that rear-guard to your hand", "return all of your units with the same card name as that unit to your hand"),
        (r"(?i)\bcard named (?:\[?)(Knight of Transcience, Maredream)\]", "card named \"$1\""),
        (r#"(?i)\bgets "AUTO\((RC|VC)\):"#, "gets \"[AUTO]($1):"),
        (r"(?i)\bchoose one of the other units in your front row\b", "choose one of your other front row units"),
        (r"(?i)\bin addition, if there is a (face up card with the same card name as your vanguard) in your damage,", "If your damage has a $1,"),
        (r"(?i)(damage has a face up card with the same card name as your vanguard, all of your units in your front row get power\+2000)\.", "$1 until end of that battle."),
        (r"(?i)\bcall up to the same number of (\w+ tokens) as (the number of [^.\n]*?) to (open )?\(RC\)", "call up to $2 $1 to $3(RC)"),
        (r"(?i)\bsearch your deck for grade 1 cards up to the number of (cards with [^.\n]*? in your soul) \+1, call", "search your deck for up to the number of $1 +1 grade 1 cards, call"),
        (r"(?i)\bcall the same number of cards as (the number of [^.\n]*?) from the top of your deck to \(GC\)", "call the top $1 cards of your deck to (GC)"),
        (r"(?i)\bsearch for (up to one card with the same card name as that (?:card|unit)) from your deck\b", "search your deck for $1"),
        (r"(?i)\bput that unit to the bottom of their deck\b", "put it on the bottom of the deck"),
        (r"(?i)\bchoose any number of cards from your drop with different grades other than \[heal\] and \[over\]", "choose any number of cards with different grades other than [Heal] and [Over] from your drop"),
        (r"(?i)\ba card from your drop with original shield 15000\b", "a card with original Shield 15000 from your drop"),
        (r"(?i)\bwith same race as your vanguard\b", "with the same race as your vanguard"),
        (r"(?i)\b(all of your front row <[^<>]+>) and (<[^<>]+> get )", "$1 or $2"),
        (r"(?i)\bfrom your drop (with the same race as your vanguard and different card names)", "$1 from your drop"),
        (r#"(?i)\byou get (an?) ("[^"\n]+") crest\b"#, "get $1 $2 crest"),
        (r"(?i)\bstand that unit that attacked\b", "[Stand] that unit"),
        // attacks made by an effect
        (r"(?i)\[?stand\]? all of your opponent's rear-guards that were chosen and dominate them\b", "[Stand] and dominate all of your opponent's rear-guards that were chosen"),
        (r"(?i)\bdominate all of your opponent's vanguards, and attack\. For that battle, that vanguard battles all of your opponent's rear-guards\b", "dominate all of your opponent's vanguards, and they attack all of your opponent's rear-guards"),
        (r"(?i)\bIf (that|the) attack did not hit, (at the end of that battle), ", "At the end of that battle, if $1 attack did not hit, "),
        (r"(?i)\bIf (that|the) attack did not hit, (\[?stand\]? (?:this|that) unit) at the end of that battle\b", "At the end of that battle, if $1 attack did not hit, $2"),
        (r"(?i)\b(attack your opponent's (?:vanguard|other unit)), and (at the end of that battle), ", "$1. At the end of that battle, "),
        (r"(?i)\b(attacks? your opponent's (?:vanguard|other unit)), and (retire that dominated unit) at the end of that battle\b", "$1. At the end of that battle, retire it"),
        (r"(?i)\battack your opponent's vanguard, (at the end of that battle), ", "attack your opponent's vanguard. At the end of that battle, "),
        // grades beside the vanguard's, wherever they stand
        (r"(?i)\bwith (?:the same grade as your vanguard or lower|grades (?:less than or equal to|equal to or less than) your vanguard(?:'s grade)?)", "with grade less than or equal to your vanguard's grade"),
        (r"(?i)\bdifferent grades from each other\b", "different grades"),
        (r"(?i)\b(cards?|units?) from your (soul|drop|hand|deck|damage|bind) (with grade less than or equal to your vanguard(?:'s grade)?)( and(?: with)? different grades)?(,| and\b|\.)", "$1 $3$4 from your $2$5"),
        (r"(?i)\b(an?|one|up to one) (card|unit card|unit|normal unit) ((?:with [^,.\n]{3,80}? )?)from your face up damage\b", "$1 face up $2 ${3}from your damage"),
        (r"(?i)\b(call it to \(RC\)(?: as \[Rest\])?) if (its grade is|it is grade) (?:less than or equal to|equal to or less than) your vanguard(?:'s grade)?, and discard it if (?:not|it is not)\b", "if its grade is less than or equal to your vanguard's grade, $1, and if it is not, discard it"),
        (r#"(?i)\bchoose (?:an?|(up to )one) ("[^"\n]+") on your \(VC/RC\)"#, "choose ${1}one of your units named $2"),
        (r#"(?i)\bchoose (?:an?|(up to )one) ("[^"\n]+") on your \(RC\)"#, "choose ${1}one of your rear-guards named $2"),
        (r"(?i)\bput the top card of your deck in (?:the|your) damage\b", "put the top card of your deck into your damage"),
        (r"(?i)\bone of the rear-guards that boosted (?:for|in|during) that battle\b", "one of your rear-guards that boosted for that battle"),
        (r"(?i)\byour opponent puts all of their (rear-guards[^,.\n]*?) on the bottom of their deck\b", "put all of your opponent's $1 on the bottom of the deck"),
        (r"(?i)\bpower ?(\d+) million\b", "Power ${1}000000"),
        (r"(?i)(\bunits get )power (\d{4,5})\b", "${1}Power+$2"),
        (r"(?i)\bcan attack your opponent's back row rear-guards? when they would attack\b", "can attack your opponent's back row rear-guards"),
        // where on the field an ability works
        (r"(\[(?:AUTO|ACT|CONT)\]\s*:?\s*)\(RC\) in the (left|right) column of the front row\s*:?", "${1}Front Row $2 (RC):"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*:?\s*)\(RC\) in (?:the|your) (back|front) row\s*:?", "${1}$2 row (RC):"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*:?\s*)Back Row Middle\b", "${1}Back Row Center"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*:?\s*)\[Front Row \(RC\)\]", "${1}Front Row (RC)"),
        (r"\bLB(\d)\b", "[Limit-break $1]"), (r"\[Limit-break\](\d)", "[Limit-break $1]"),
        (r"\[Turn 1\]", "[1/turn]"),
        // one line for the circles, one for the other places
        (r"(?m)(\[CONT\]\s*)(\((?:VC|RC|VC/RC|GC)\))/((?:Hand|Deck|Drop|Soul|Bind|Trigger Zone|/)+)\s*:([^\n]*\bgets? (?:grade|Power|Shield)[^\n]*)", "${1}$2:$4\n${1}$3:$4"),
        (r"(?m)(\[CONT\]\s*)((?:Hand|Deck|Drop|Soul|Bind|Trigger Zone|/)+)/(\((?:VC|RC|VC/RC|GC)\))\s*:([^\n]*\bgets? (?:grade|Power|Shield)[^\n]*)", "${1}$3:$4\n${1}$2:$4"),
        // a state the ride brought along
        (r#"(?i)\b(by riding from a unit with "[^"\n]+" in its different card name from this unit or) from (a unit in the)\b"#, "$1 $2"),
        (r"(?i)\bif persona ride was not activated by this ride\b", "if you did not persona ride this turn"),
        (r"(?i)\b(they become \[(?:Deal|Mental Pollution)\] state), (?:they get|and get) ", "$1, and they get "),
        (r"(?i)\b(it becomes \[(?:Deal|Mental Pollution)\] state), (?:it gets|and gets) ", "$1, and it gets "),
        (r"(?i)\b(all of your rear-guards) (become \[Deal\] state, and) they get ", "$1 $2 $1 get "),
        (r"(?i)\bretire those unit\.", "retire those units."),
        // more units for a vanguard of a higher grade
        (r"(?i)\bchoose one of your opponent's vanguards, and choose (one|two) of your (opponent's rear-guards|rear-guards|units) for every two grades of that unit\. (?:(retire) all of those chosen rear-guards|All of (?:your chosen|those) units get)\b", "choose one of your opponent's vanguards. Choose $1 of your $2 for every two grades of that unit. <<$3>>"),
        (r"(?i)<<retire>>", "Retire them"), (r"<<>>", "They get"),
        // the second number is about the same turn as the first
        (r"(?i)\b(you called (?:two|three) or more rear-guards this turn, [^\n]*?\. If you called (?:three|four|five) or more rear-guards), ", "$1 this turn, "),
        // the mark of a kind of card
        (r"(?i)\b(one|two|three|four|five)\[(critical|draw|heal|front|over)\]", "$1 [$2]"),
        (r"(?i)\bcall the revealed card to \(RC\) if it is ([^.\n]+?), and discard it if (?:it is )?not\.", "If the revealed card is $1, call it to (RC), and if it is not, discard it."),
        (r"(?i)(\bthis unit gets power(\+\d+)\. if [^.\n]+, all of your) (front row units get power)(\+\d+) instead of this unit\.", "$1 other front row units also get Power$4."),
        (r"(?i)\buntil end of turn, you can play an additional order, and (?:you )?cannot play orders other than ", "you can play an additional order this turn, and until end of turn, you cannot play orders other than "),
        (r"(?i)\byour vanguard's drive does not decrease by that unit's effects until end of turn\b", "your vanguard's drive does not decrease until end of turn"),
        (r"(?i)\ban event with a different card name\b", "an Event card with a different card name"),
        (r"(?i)\[counter-blast (\d) &\[soul-blast (\d)\]", "[Counter-Blast $1 & Soul-Blast $2]"),
        // the inner bracket of a cost closed too early
        (r#"(?i)\[(counter-blast \d+ & soul-blast(?: \d+)?)\] ((?:\d|grade \d|cards? |")[^\[\]\n]*\])"#, "[$1 $2"),
        (r"(?i)(\[counter-blast \d+\]) \]", "$1"),
        (r"(?i)\byou cannot play orders this turn\.", "Until end of turn, you cannot play orders."),
        (r"(?i)(\bif [^,.\n]+?), (-\d{4,5}) instead of (-\d{4,5})\.", "$1, it gets Power$2 instead of $3."),
        (r"\bcard0\b", "card"),
        (r"(?im)^\s*(\[cost\]\[+[^\n]+?\]) to play this card!", "Play this with $1!"),
        (r"(?i)\b(one|two|three|four|five) or more different (?-i:(Magick|Tiding|Music|Arena|Gem|Codex|Song|Grimoire))(?:s|es| cards)?\b", "$1 or more $2 cards with different card names"),
        (r"(?i)\b(one|two|three|four|five) or more different (<[^<>\n]+> rear-guards)\b", "$1 or more $2 with different card names"),
        (r#"(?i)\byou have one or more of each units with ("[^"\n]+") in its card name and ("[^"\n]+") on your \((?:VC\) or \(RC|VC/RC)\)"#, "you have a unit with $1 in its card name and a $2"),
        (r"(?i)\[counter-blast\](\d)\]", "[Counter-Blast $1]"),
        (r"(?im)^\s*\[happy toys\]\s*(?:\([^)\n]*\))?\s*$", ""),
        (r"(?i)\[happy toys\]", "<Happy Toys>"),
        // orders
        (r"(?i)\b(when) this song is sung\b", "$1 this card is sung"),
        (r"(?i)\brest three research cards in order zone\b", "rest three Research cards from your order zone"),
        (r"(?i)\b(it gets|that unit cannot intercept), and cannot \[stand\] during stand phase\b", "$1, and it cannot [Stand] during your opponent's next stand phase"),
        // BanG Dream!
        (r"(?i)\b(\w+ or more) musics\b", "$1 Music cards"),
        (r"(<[^<>\n]+>)(unit|card|rear-guard|vanguard)", "$1 $2"),
        (r"(?i)\bthat the (<[^<>\n]+>) on your \(VC(?:/|\) or \()RC\) attacked\b", "that your $1 attacked"),
        (r#"(?i)\byou may "(draw a card, and [^"\n.]+)"\."#, "you may $1."),
        (r"(?i)\bIf you looked at the cards, ", "If you did, "),
        (r"(?i)\bsearch for up to (\w+) <[^<>\n]+> unit cards in total instead of one\b", "search for up to $1 cards instead of one"),
        (r"(?i)\bthat is different from (?:the cards|among them) in your bind\b", "with a different card name from cards in your bind"),
        (r"(?i)\bin their different card names (from all of your rear-guards) from your (drop|soul)\b", "in their card names with different card names $1 from your $2"),
        (r"(?i)\ball of those called units\b", "those called units"),
        (r"(?i)\bin the same column as that \[stand\] unit\b", "in the same column as that unit"),
        (r"(?i)\bperform (one of the following) for each (grade of your opponent's vanguard)\.", "For each $2, perform $1."),
        (r"(?i)\ball of your opponent's units' power cannot be increased from trigger effects\b", "until end of turn, the Power of all of your opponent's units cannot be increased by trigger effects"),
        (r#"(?i)\[Stand\] one of your units with ("[^"\n]+") in its card name, one of your units with ("[^"\n]+") in its card name, one of your units with ("[^"\n]+") in its card name, and one of your units with ("[^"\n]+") in its card name\."#, "choose one each of your units with $1, $2, $3, $4 in their card names, and [Stand] them."),
    ] { s = sub(&s, re, to); }
    s
}

/// "Additional Effect - ..." of an over trigger, and the text without it.
pub(super) fn additional(t: &str) -> (Option<String>, String) {
    let Some(m) = cached(r"(?im)^\s*addi?tional effect\s*-\s*").find(t) else { return (None, t.to_string()); };
    let rest = &t[m.end()..];
    let end = cached(r"(?im)\n\s*(?:play effect\b|\[(?:auto|act|cont)\])").find(rest).map(|x| x.start()).unwrap_or(rest.len());
    let left = format!("{}{}", &t[..m.start()], &rest[end..]);
    let left = sub(&left, r"(?im)^\s*play effect\s*(?:\([^)\n]*\))?\s*-\s*", "");
    (Some(rest[..end].trim().replace('!', ".")), left)
}

pub(super) fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    macro_rules! back { () => {{ p.s = start; return None; }} }
    let stats = |t: Target, flag: &str, dur| Step::Do(t, Act::Stats { mods: StatMods { flags: vec![flag.into()], ..Default::default() }, dur, per: None, grant: vec![] });
    if p.is(r"(?:you )?activate persona ride\b") { return Some(Step::PersonaRide); }
    if p.is(r"your vanguard's drive does not decrease until end of turn\b") { return Some(stats(Target::Group { who: Side::Me, zone: Zone::VC, filter: Default::default() }, "drive_fixed", Duration::Turn)); }
    if p.is(r"(?:until end of turn, )?the next time you would alchemagic an order and play it(?: this turn)?, ") {
        if let Some(c) = p.m(r"reduce that cost by \[counter-blast (\d+)\]") { return Some(Step::AlchemagicLess { cb: c[1].parse().ok()?, free_sb: false }); }
        if p.is(r"you may choose not to pay all of that cost's \[soul-blast\]") { return Some(Step::AlchemagicLess { cb: 0, free_sb: true }); }
        back!();
    }
    // a declared name, grade or kind of card
    if p.is(r"declare a card name\b") { return Some(Step::Declare("name", 0, 0)); }
    if let Some(c) = p.m(r"(?:choose|declare) a grade(?: from (\d) to (\d)(?:,(?: and)? declare it)?|(?:,| and) declare it)\b") {
        let (a, b) = if c[1].is_empty() { (0, 5) } else { (c[1].parse().ok()?, c[2].parse().ok()?) };
        return Some(Step::Declare("grade", a, b));
    }
    if p.is(r"declare either normal unit or trigger unit\b") { return Some(Step::Declare("kind", 0, 0)); }
    // what a player cannot do for the rest of the turn
    if let Some(c) = p.m(r"you cannot (persona ride|activate persona ride with other card effects|ride by card effects|normal ride)(?: until end of turn| during (?:that|this) ride phase)?") {
        if !ends(p) { back!(); }
        return Some(Step::TurnFlag(match c[1].to_lowercase().as_str() { "ride by card effects" => "turn:no_effect_ride", "normal ride" => "turn:no_normal_ride", _ => "turn:no_persona" }));
    }
    if p.is(r"(?:until end of turn, )?when you would soul-charge by your card's ability, increase that number by (?:1|①|one)") { return Some(Step::TurnFlag("turn:soul+1")); }
    if p.is(r#"you cannot \[?rest\]? any magicks in your order zone other than by the ability of a unit with "magick caster" in its card name until end of turn\b"#) { return Some(Step::TurnFlag("turn:no_magick")); }
    if p.is(r"you perform an additional battle phase after this turn's original battle phase\b") { return Some(Step::TurnFlag("turn:battle_phase")); }
    if p.is(r"you (?:can|may) play (?:one more|an additional|one additional) blitz order (?:this|that) turn\b") { return Some(Step::TurnFlag("turn:blitz+1")); }
    if let Some(c) = p.m(r"put (?:it|that card|that unit|them) and this (?:card|unit) ") {
        let _ = c;
        let to = dest(p)?;
        return Some(Step::If(vec![], vec![Step::Do(it_target(fx), Act::To(to)), Step::Do(Target::This, Act::To(to))]));
    }
    // the attack goes to another unit
    if p.is(r"change the unit being attacked to that unit\b") { return Some(Step::Redirect(it_target(fx), false)); }
    if p.is(r"the unit that is being attacked during that battle changes to that unit, and all of your guardians guard that unit\b") { return Some(Step::Redirect(it_target(fx), true)); }
    // attacks made by an effect
    if let Some(c) = p.m(r"(\[?stand\]? and )?dominate ") {
        let t = subject(p, fx)?;
        fx.chosen = true;
        return Some(Step::Dominate(t, !c[1].is_empty()));
    }
    {
        let t = if p.is(r"(?:each (?:of them )?)?attacks?\b") { p.s = start; Some(it_target(fx)) } else if p.is(r"(?:it|that unit|this unit|they|those units|each)\s+attacks?\b") { p.s = start; if p.is(r"each\b") { Some(it_target(fx)) } else { subject(p, fx) } } else { p.s = start; None };
        if let Some(c) = p.m(r"\s*(?:each (?:of them )?)?attacks? (your opponent's vanguards?|your opponent's other unit|all of your opponent's rear-guards|your opponent's rear-guard in the back row|your opponent's rear-guard)(?: with (this unit|that unit|it))?(?: one at a time)?") {
            let at = match c[1].to_lowercase().trim_start_matches("your opponent's ") { "other unit" => crate::engine::state::AttackAt::Other, "all of your opponent's rear-guards" => crate::engine::state::AttackAt::AllRear, "rear-guard in the back row" => crate::engine::state::AttackAt::BackRear, "rear-guard" => crate::engine::state::AttackAt::Rear, _ => crate::engine::state::AttackAt::Vanguard };
            let t = match c[2].to_lowercase().as_str() { "this unit" => Some(Target::This), "" => t, _ => Some(it_target(fx)) };
            if let Some(t) = t.filter(|_| ends(p) || p.s.starts_with(',')) { return Some(Step::Attack(t, at)); }
        }
        p.s = start;
    }
    // "until end of turn, you cannot play orders": a rule for the player, as a crest would give it
    {
        let head = if p.is(r"until end of this fight,\s*") { Some(Duration::Always) } else { duration(p).filter(|_| p.is(r",\s*")) };
        let at = p.s;
        if let Some((_, cs)) = super::cont::side_rule(p) {
            let said = at[..at.len() - p.s.len()].to_string();
            if cs.is_empty() && (ends(p) || p.s.starts_with(',') || p.s.trim_start().starts_with("until")) {
                if let Some(d) = head.or_else(|| late(p)).or(fx.dur) {
                    let you = if said.to_lowercase().starts_with("cannot") { format!("you {}", said) } else { said };
                    if let Ok(Some(mut ab)) = block(AbilityKind::Cont, &format!(":{}.", you)) {
                        ab.zones = vec!["crest".into()];
                        return Some(Step::PlayerRule(Box::new(ab), d));
                    }
                }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"(it|they|that card) can be played from (drop|soul)( and leaves to the bottom| and leaves to bind)?\b") {
        let Some(d) = late(p).or(fx.dur) else { back!() };
        let _ = &c[1];
        let f = format!("play_from:{}{}", c[2].to_lowercase(), if c[3].is_empty() { "" } else if c[3].ends_with("bind") { ":bind" } else { ":bottom" });
        return Some(stats(it_target(fx), &f, d));
    }
    if let Some(c) = p.m(r"(this|that) unit also gets the card name of (this|that) unit\b") {
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        let who = |w: &str| if w.eq_ignore_ascii_case("this") { Target::This } else { it_target(fx) };
        return Some(Step::Match { to: who(&c[1]), of: who(&c[2]), what: vec!["name"], dur });
    }
    if let Some(c) = p.m(r"add this unit's power to (its|that unit's|this unit's) power\b") {
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::AddPower { to: if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) }, of: Target::This, original: false, dur });
    }
    // a rule for the opponent; "your next turn" is theirs, seen from the other side
    if let Some(c) = p.m(r"(?:until end of (turn|your opponent's next turn|your next turn), )?your opponent (?:also )?gets «(\d+)»(?: until end of (turn|your opponent's next turn|your next turn))?") {
        let w = if c[1].is_empty() { c[3].to_lowercase() } else { c[1].to_lowercase() };
        let dur = match w.as_str() { "turn" => Duration::Turn, "your opponent's next turn" => Duration::NextTurn, "" => match late(p).or(fx.dur) { Some(d) if d != Duration::Battle => d, _ => back!() }, _ => back!() };
        let text = QUOTED.with(|q| q.borrow().get(c[2].parse::<usize>().unwrap_or(9999)).cloned())?;
        let body = sub(&text, r"(?i)^\s*\[cont\]\s*:?\s*", "");
        if cached(r"(?i)^\s*\[").is_match(&body) { back!() }
        let Ok(Some(mut ab)) = block(AbilityKind::Cont, &format!(":{}", body)) else { back!() };
        if ab.manual_note.is_some() { back!() }
        ab.zones = vec!["crest".into()];
        return Some(Step::Opp(vec![Step::PlayerRule(Box::new(ab), dur)]));
    }
    if let Some(c) = p.m(r"(this unit's|that unit's|its) power becomes your vanguard's power\b") {
        let t = if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) };
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::Match { to: t, of: everyone(Side::Me, Zone::VC), what: vec!["power"], dur });
    }
    if let Some(c) = p.m(r"(this unit|that unit|it) does not \[?stand\]? (?:during|in) your next stand phase\b") {
        return Some(stats(if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) }, "skip_stand", Duration::Always));
    }
    if let Some(c) = p.m(r"increase this unit's power by the sum of the original power of the (?:units|cards) (retired|paid|put into soul) (?:as|for) (?:the|this) cost\b") {
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::AddPower { to: Target::This, of: Target::Moved(paid_word(&c[1])), original: true, dur });
    }
    // damage without a check
    if p.is(r"put the top card of your deck (?:in|into) (?:your|the) damage face down\b") { return Some(Step::If(vec![], vec![Step::TakeTop(1), Step::Do(Target::Chosen, Act::To(Dest::DamageDown))])); }
    if let Some(c) = p.m(&format!(r"choose (up to )?(?:an?|{}) cards?(?: in total)? (?:on|from) your (?:circles?) (?:or|and)(?: in)?(?: your)? damage\b", NUM)) {
        let max = if c[2].is_empty() { 1 } else { parse_num(&c[2])? };
        fx.chosen = true;
        return Some(Step::ChooseFrom { from: vec![(Side::Me, Zone::Damage), (Side::Me, Zone::Field)], filter: CardFilter { face_up: Some(false), ..Default::default() }, min: if c[1].is_empty() { max } else { 0 }, max, add: false });
    }
    if let Some(c) = p.m(r"choose (up to one|a|one) (?:of any player's )?locked cards?\b") {
        if !cached(r"(?i)^,? and (?:unlock|you may unlock)\b").is_match(p.s) { back!(); }
        fx.chosen = true;
        return Some(Step::ChooseFrom { from: vec![(Side::Me, Zone::Locked), (Side::Opp, Zone::Locked)], filter: Default::default(), min: usize::from(!c[1].to_lowercase().starts_with("up")), max: 1, add: false });
    }
    // the unit this card is under
    if p.is(r"choose one of this (?:card|unit)'s outerdress units\b") { fx.chosen = true; return Some(Step::Take(Target::Host)); }
    // the unit this one boosted
    if p.is(r"choose one of (?:the|those) boosted (?:rear-guards|units)\b") && fx.event { fx.chosen = true; return Some(Step::Take(Target::EventCard)); }
    if p.is(r"put a cradle marker on (?:it|each of them|them|that unit)\b") { return Some(Step::Cradle(it_target(fx))); }
    if p.is(r"you may reveal (?:it|them|that card)\b") { return Some(Step::May("Reveal it?".into(), vec![Step::Do(it_target(fx), Act::To(Dest::Reveal))])); }
    if let Some(c) = p.m(r"(until end of turn, )?double its power\b") {
        let of = it_target(fx);
        if !c[1].is_empty() { fx.dur = Some(Duration::Turn); }
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::Double { of, critical: false, dur });
    }
    if let Some(c) = p.m(r"double the power( and critical)? of ") {
        let t = subject(p, fx)?;
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::Double { of: t, critical: !c[1].is_empty(), dur });
    }
    { let at = p.s; let d = if p.is(r"until end of this fight\b") { Some(Duration::Always) } else { duration(p) }; if d.is_none() || !cached(r"(?i)^,\s*(?:you )?get «").is_match(p.s) || !p.is(r",\s*") { p.s = at; } }
    if let Some(c) = p.m(r"(?:you )?get «(\d+)»|you (?:also )?get «(\d+)»") {
        let n: usize = c.get(1).or(c.get(2))?.as_str().parse().ok()?;
        let text = QUOTED.with(|q| q.borrow().get(n).cloned())?;
        let at = p.s;
        let dur = if p.is(r" until end of this fight\b") { Duration::Always } else { p.s = at; if fx.fight { Duration::Always } else { match late(p).or(fx.dur) { Some(d) => d, None => back!() } } };
        let (kind, body) = (if text.to_lowercase().starts_with("[auto]") { AbilityKind::Auto } else if text.to_lowercase().starts_with("[cont]") { AbilityKind::Cont } else { back!() }, text[text.find(']')? + 1..].trim().to_string());
        let Ok(Some(mut ab)) = block(kind, &body) else { back!() };
        if ab.manual_note.is_some() { back!() }
        ab.zones = vec!["crest".into()];
        return Some(Step::PlayerRule(Box::new(ab), dur));
    }
    if let Some(c) = p.m(r"use (this unit|that card|that unit)'s sinastery\b") {
        return Some(Step::Persona(PersonaDo::Own(if c[1].to_lowercase().starts_with("this") { Target::This } else { Target::Moved("paid") })));
    }
    if p.is(r"draw up to one card for every two of your opponent's open circles in total of their \(RC\) and \(GC\)") {
        let per = Per { what: Counted::OpenAll(Side::Opp), div: 2, ..Per::just(0) };
        return Some(Step::If(vec![], vec![Step::Amount(per), Step::May("draw that many cards".into(), vec![Step::Draw(SAME)])]));
    }
    if p.is(r"retire all of your opponent's rear-guards and guardians\b") {
        return Some(Step::If(vec![], [Zone::RC, Zone::GC].map(|z| Step::Do(everyone(Side::Opp, z), Act::Retire)).to_vec()));
    }
    if p.is(r"(?:until end of turn, )?you also perform drive checks for the battles your rear-guards attack\b") {
        let Some(d) = late(p).or(fx.dur) else { back!() };
        return Some(stats(everyone(Side::Me, Zone::RC), "drive_checks", d));
    }
    if let Some(c) = p.m(r"put (up to one|a) card from your soul face down as a divine gauge for ") {
        let t = if p.is(r"(?:each of )?(?:it|them|that unit|those units)\b") { it_target(fx) } else if p.is(r"this unit\b") { Target::This } else { back!() };
        return Some(Step::Divine { to: t, may: c[1].to_lowercase().starts_with("up") });
    }
    if p.is(r"you lose this ability\b") && ends(p) { return Some(Step::Do(Target::This, Act::To(Dest::Removed))); }
    p.s = start;
    // the duration may stand in front of it
    if p.is(r"until end of this fight,\s*") && !cached(r"(?i)^you cannot (?:normal )?ride\b").is_match(p.s) { p.s = start; }
    let start = p.s;
    if let Some(c) = p.m(r"you cannot (?:normal )?ride( (?:until end of|this) turn)?\b") {
        if ends(p) && (!c[1].is_empty() || fx.dur.is_some()) { return Some(Step::NoRide(CardFilter::default(), if c[1].is_empty() { fx.dur? } else { Duration::Turn })); }
    }
    p.s = start;
    if p.is(r"you cannot ride (?:units|cards) without ") {
        let q = p.m(&format!(r"{} in (?:its|their) card names?\b", NAMES))?;
        let f = CardFilter { not_has: quoted(&q[1]), ..Default::default() };
        let Some(d) = until(p, fx) else { back!() };
        return Some(Step::NoRide(f, d));
    }
    if p.is(r"you cannot ride ") {
        if let Some((f, _)) = filter(p) { if let Some(d) = until(p, fx) { return Some(Step::NoRide(f, d)); } }
        back!();
    }
    if let Some(c) = p.m(r"call (?:it|that card) to \(RC\) if it is an? ") {
        let _ = c;
        let (f, _) = filter(p)?;
        let c = p.m(r", and (put it into (?:your )?hand|discard it|put it into (?:your )?(?:soul|drop)) if (?:it has the same card name as (your vanguard)|(not|it is not))\b")?;
        let to = if c[1].to_lowercase().contains("hand") { Dest::Hand } else if c[1].to_lowercase().contains("soul") { Dest::Soul } else { Dest::Drop };
        let other = Step::Do(it_target(fx), Act::To(to));
        let call = Step::Do(it_target(fx), Act::Call(CallSpot::default()));
        let second = if c[2].is_empty() { other } else { Step::If(vec![Cond::Picked(CardFilter { same_name_as_vg: true, ..Default::default() })], vec![other]) };
        return Some(Step::Either(vec![Cond::Picked(f)], Box::new(call), Box::new(second)));
    }
    // "until end of turn, they become [Deal] state", "this unit is in the UnisonDress state until end of this fight"
    {
        let at = p.s;
        let mut lead = p.is(r"until end of this fight\b,?\s*").then_some(Duration::Always);
        if lead.is_none() { lead = duration(p); if lead.is_some() { p.is(r",?\s*(?:and )?"); } else { p.s = at; } }
        if let Some(t) = subject(p, fx) {
            if let Some(c) = p.m(r" (?:becomes?|(?:are|is) in the) (?:in )?(?:the )?\[?(deal|zombie|unisondress|malwyrm|mental pollution)\]?(?: state)?\b\]?") {
                let d = lead.or_else(|| p.is(r" until end of this fight\b").then_some(Duration::Always)).or_else(|| late(p)).or(fx.dur);
                if let Some(d) = d {
                    // the words in front are also about what comes next
                    if lead.is_some() && d != Duration::Always { fx.dur = lead; }
                    return Some(stats(t, match c[1].to_lowercase().as_str() { "deal" => "deal", "zombie" => "zombie", "malwyrm" => "malwyrm", "unisondress" => "unisondress", _ => "mental pollution" }, d));
                }
            }
        }
        p.s = at;
    }
    // subject first
    if let Some(t) = subject(p, fx) {
        if let Some(c) = p.m(r" battles all of your opponent's (front row )?units(?: for that battle)?\b") {
            if ends(p) { return Some(stats(t, if c[1].is_empty() { "battle_all" } else { "battle_front" }, late(p).or(fx.dur).unwrap_or(Duration::Battle))); }
            back!();
        }
        if p.is(r" battles all of your opponent's units in a column\b") { return Some(stats(t, "battle_column", late(p).or(fx.dur).unwrap_or(Duration::Battle))); }
        if let Some(c) = p.m(r#" (?:also )?loses? "(restraint|twin drive!*|triple drive!*)"(?:\(\[twin drive!*\]\))?"#) {
            let Some(d) = late(p).or(fx.dur).or(ends(p).then_some(Duration::Turn)) else { back!() };
            if c[1].eq_ignore_ascii_case("restraint") { return Some(stats(t, "free_restraint", d)); }
            return Some(Step::SetTo { to: t, critical: None, drive: Some(1), dur: d });
        }
        if let Some(c) = p.m(r" cannot (?:be )?move[d]? to (?:other|another) (?:\(RC\)|circles?)( (?:nor|or|and cannot) boost)?") {
            let mut fl = vec!["no_move".to_string()];
            if !c[1].is_empty() { fl.push("no_boosting".into()); }
            let Some(d) = late(p).or(fx.dur) else { back!() };
            if !ends(p) { back!() }
            return Some(Step::Do(t, Act::Stats { mods: StatMods { flags: fl, ..Default::default() }, dur: d, per: None, grant: vec![] }));
        }
        if p.is(r" gets? this unit's power\b") { let Some(d) = late(p).or(fx.dur) else { back!() }; return Some(Step::AddPower { to: t, of: Target::This, original: false, dur: d }); }
    }
    p.s = start;
    None
}

/// "Perform one of the following." with the lines after it, how many of them, and when it is more.
pub(super) fn perform(p: &mut P, fx: &Fx, after: &str) -> Option<Step> {
    let start = p.s;
    // "For each grade of your opponent's vanguard, perform one of the following."
    let each = p.is(r"for each grade of your opponent's vanguard, ").then(|| Per { parts: vec![], what: Counted::VgGrade(Side::Opp), div: 1, plus: 0, max: None });
    let r = perform_inner(p, fx, after);
    if r.is_none() { p.s = start; }
    r.map(|s| match each { Some(per) => Step::Repeat(per, vec![s]), None => s })
}

fn perform_inner(p: &mut P, fx: &Fx, after: &str) -> Option<Step> {
    const WHAT: &str = r"(?:the )?(?:following effects|following abilities|following|effects below|abilities below)(?: effects)?";
    let c = p.m(&format!(r#"(?:perform|choose|do|activate) (one|two|three|all|either|both) of {WHAT}(?: and perform (?:it|them))?(?: (?:according to|depending on|based on) (your vanguard's card name|(?:the grade of )?your vanguard(?: with "[^"]+" in its card name)?(?:'s grade)?))?(, and shuffle (?:the|your) deck)?\s*[.:]?\s*$"#))?;
    let (pre, list) = after.split_once('・')?;
    let by_label = !c[2].is_empty();
    let by_name = c[2].to_lowercase().ends_with("card name") && !c[2].contains('"');
    // "the grade of your vanguard with "X" in its card name": another vanguard has none
    let named = quoted(&c[2]);
    let mut opts: Vec<(String, Vec<Step>)> = Vec::new();
    let mut keys: Vec<Cond> = Vec::new();
    for o in list.split('・').map(str::trim).filter(|o| !o.is_empty()) {
        let mut body = o;
        if by_label {
            let m = cached(if by_name { r#"(?s)^"([^"]+)"()\s*[-－]\s*(.+)$"# } else { r"(?is)^grade (\d+)(?: or (less|greater))?\s*[-－]\s*(.+)$" }).captures(o)?;
            let mut f = CardFilter::default();
            if by_name { f.names = vec![m[1].to_lowercase()]; } else { grade_words(&mut f, &m[1], m.get(2).map_or("", |x| x.as_str())); f.name_has = named.clone(); }
            keys.push(count(Side::Me, Zone::VC, f, Cmp::Ge, 1));
            body = m.get(3)?.as_str();
        }
        let mut f2 = Fx { chosen: fx.chosen, event: fx.event, ..Default::default() };
        let (mut st, left) = effect(body, &mut f2);
        if let Some(l) = left { stuck(o); st.push(Step::ByHand(l)); }
        if st.is_empty() { return None; }
        opts.push((o.to_string(), st));
    }
    if opts.len() < 2 { return None; }
    let shuffle = |s: Step| if c[3].is_empty() { s } else { Step::If(vec![], vec![s, Step::Shuffle]) };
    if by_label { return pre.trim().is_empty().then(|| shuffle(Step::Branch(keys.into_iter().zip(opts).map(|(k, o)| (vec![k], o.1)).collect()))); }
    let so_many = |w: &str| -> Option<Step> { Some(match w.to_lowercase().as_str() {
        "one" | "either" => Step::OneOf(opts.clone()),
        "all" | "both" => Step::If(vec![], opts.iter().flat_map(|o| o.1.clone()).collect()),
        w => { let n = parse_num(w)?; if n >= opts.len() { Step::If(vec![], opts.iter().flat_map(|o| o.1.clone()).collect()) } else { Step::SomeOf(n, opts.clone()) } }
    }) };
    let mut out = so_many(&c[1])?;
    // "If ..., perform all of the following instead."
    let mut q = P::new(pre);
    let mut first = Vec::new();
    while !q.done() {
        // a sentence of its own before the list is done in any case
        if !cached(r"(?i)\binstead\b").is_match(q.s) {
            let (st, left) = effect(q.s.trim(), &mut Fx { event: fx.event, ..Default::default() });
            if left.is_some() || st.is_empty() { return None; }
            first = st;
            break;
        }
        q.m(r"[\s,]*(?:and )?if ")?;
        let k = conds(&mut q)?;
        let m = q.m(&format!(r"\s*,\s*(?:you )?perform (two|three|all|both)(?: of (?:{WHAT}|them|these))? instead(?: of (?:one|two))?\s*\.?\s*"))?;
        out = Step::Either(k, Box::new(so_many(&m[1])?), Box::new(out));
    }
    if !first.is_empty() { first.push(out); out = Step::If(vec![], first); }
    Some(shuffle(out))
}

/// "If ..., reveal it and put it into hand instead of calling it.": the call before, or the hand.
pub(super) fn hand_instead(s: &str, steps: &mut [Step]) -> bool {
    let mut p = P::new(s);
    if !p.is(r"\s*(?:then, )?if ") { return false; }
    let Some(c) = conds(&mut p) else { return false; };
    let Some(m) = p.m(r"\s*,\s*(?:you may )?(?:reveal it,? and )?(?:put|return) (?:it|that card) (?:in)?to (?:your )?hand instead(?: of (?:calling it|(?:in)?to (?:your )?(?:the )?soul))?\s*\.?\s*$") else { return false; };
    let _ = m;
    fn last(steps: &mut [Step]) -> Option<&mut Step> {
        for s in steps.iter_mut().rev() {
            match s {
                Step::Do(Target::Chosen, Act::Call(_)) | Step::Do(Target::Chosen, Act::To(Dest::Soul)) => return Some(s),
                Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) => if let Some(x) = last(v) { return Some(x); },
                _ => {}
            }
        }
        None
    }
    let Some(x) = last(steps) else { return false; };
    let was = x.clone();
    *x = Step::Either(c, Box::new(Step::Do(Target::Chosen, Act::To(Dest::Hand))), Box::new(was));
    true
}

/// "If ..., bind it instead of retiring it.": the last thing done to the chosen card, changed.
pub(super) fn act_instead(s: &str, steps: &mut [Step]) -> bool {
    let mut p = P::new(s);
    if !p.is(r"\s*(?:then, )?if ") { return false; }
    let Some(c) = conds(&mut p) else { return false; };
    if c.iter().any(needs_env) { return false; }
    // "search for a set order instead of a blitz order": another kind of card
    if let Some(m) = cached(r"(?i)^\s*,\s*(?:you may )?(?:choose|search for|search your deck for|look for) (?:up to one |an? |one )?(.+?) instead of (?:up to one |an? |one )(.+?)\s*\.?\s*$").captures(p.s) {
        let whole = |t: &str| { let mut q = P::new(t); let r = filter(&mut q)?; q.done().then_some(r.0) };
        // "one" stands for the kind of card itself: that is another number, not another card
        let (Some(new), Some(_)) = (whole(&m[1]), whole(&m[2])) else { return false; };
        fn pick<'a>(steps: &'a mut [Step], out: &mut Vec<&'a mut Step>) {
            for s in steps {
                match s {
                    Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) => pick(v, out),
                    Step::Choose { .. } | Step::FromLooked { .. } | Step::Search { .. } | Step::ChooseFrom { .. } => out.push(s),
                    _ => {}
                }
            }
        }
        let mut found = Vec::new();
        pick(steps, &mut found);
        let [one] = &mut found[..] else { return false; };
        let mut other = one.clone();
        match &mut other { Step::Choose { filter, .. } | Step::FromLooked { filter, .. } | Step::Search { filter, .. } | Step::ChooseFrom { filter, .. } => *filter = new, _ => return false }
        **one = Step::Either(c, Box::new(other), Box::new(one.clone()));
        return true;
    }
    let Some(m) = cached(r"(?i)^\s*,\s*(?:you may )?(.+?) instead of (retiring|binding|calling|locking|discarding|putting|returning|resting|standing) (?:it|them|that (?:unit|card|rear-guard))\b[^.]*\.?\s*$").captures(p.s) else { return false; };
    let verb = m[2].to_lowercase();
    let (new, left) = effect(&m[1], &mut Fx { chosen: true, ..Default::default() });
    let [Step::Do(Target::Chosen, act)] = &new[..] else { return false; };
    if left.is_some() { return false; }
    let fits = |a: &Act| matches!((verb.as_str(), a), ("retiring", Act::Retire) | ("calling", Act::Call(_)) | ("locking", Act::Lock { .. }) | ("binding", Act::To(Dest::Bind)) | ("discarding", Act::To(Dest::Drop)) | ("putting" | "returning", Act::To(_)) | ("resting", Act::Rest) | ("standing", Act::Stand));
    fn last<'a>(steps: &'a mut [Step], fits: &dyn Fn(&Act) -> bool) -> Option<&'a mut Step> {
        for s in steps.iter_mut().rev() {
            match s {
                Step::Do(Target::Chosen, a) if fits(a) => return Some(s),
                Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) => if let Some(x) = last(v, fits) { return Some(x); },
                _ => {}
            }
        }
        None
    }
    let Some(x) = last(steps, &fits) else { return false; };
    let was = x.clone();
    *x = Step::Either(c, Box::new(Step::Do(Target::Chosen, act.clone())), Box::new(was));
    true
}

/// "until end of this fight", here or in front.
fn until(p: &mut P, fx: &Fx) -> Option<Duration> {
    if p.is(r" until end of this fight\b") { return Some(Duration::Always); }
    if fx.fight { return Some(Duration::Always); }
    late(p).or(fx.dur)
}

/// Timings of only a few cards.
pub(super) fn timing(p: &mut P) -> Option<Trigger> {
    let mut t = Trigger::default();
    let end = |p: &mut P, t: Trigger| p.is(r"\s*,\s*").then_some(t);
    if p.is(r"when you look at your deck (?:by an effect|due to (?:an )?effects?|by (?:your|a) card's (?:effect|ability))(?: during your turn)?\b") {
        t.on = vec!["looked"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::MyTurn];
        return end(p, t);
    }
    if p.is(r"when this unit's power is increased\b") {
        t.on = vec!["powered"];
        if p.is(r" due to an effect from one of your cards") { t.when.push(Cond::EvCause(Some(Side::Me), Default::default())); } else { cause(p, &mut t)?; }
        if t.when.is_empty() { return None; }
        phase_word(p, &mut t);
        return end(p, t);
    }
    if p.is(r"when your vanguard sings a song\b") {
        t.on = vec!["sung"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::EvCause(Some(Side::Me), CardFilter { circle: Some("VC".into()), ..Default::default() })];
        return end(p, t);
    }
    if let Some(c) = p.m(r"when you operate (an?) ") {
        let _ = c;
        let (f, _) = filter(p)?;
        t.on = vec!["operated"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::EvCard(f)];
        return end(p, t);
    }
    if p.is(r"when you play an order with alchemagic\b") {
        t.on = vec!["played"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::Alchemagic];
        return end(p, t);
    }
    None
}

pub(super) fn cond(p: &mut P) -> Option<Cond> {
    let start = p.s;
    let not = |c: Cond| Cond::Not(Box::new(c));
    let num = |parts: Vec<(Side, Zone, CardFilter)>, what, cmp, n: usize| Cond::Num { per: Per { parts, what, div: 1, plus: 0, max: None }, cmp, n: n as i64 };
    let myself = |f: CardFilter| Cond::SelfMatches(f);
    if p.is(r"(?:this unit|it) is boosted by an? ") {
        if let Some((f, _)) = filter(p) { return Some(count(Side::Me, Zone::Field, CardFilter { booster: true, ..f }, Cmp::Ge, 1)); }
        p.s = start;
    }
    if p.is(r"(?:its|that card's|that unit's|the revealed card's) grade is (?:less than or equal to|equal to or less than) (?:your |the )vanguard(?:'s(?: grade)?)?\b") { return Some(Cond::Picked(CardFilter { grade_le_vg: true, ..Default::default() })); }
    // "you have one unit each with "A", "B", "C" in their card names"
    if let Some(c) = p.m(r#"(?:you have |your \(VC/RC\) ha(?:ve|s) )?one (?:of each )?unit (?:each )?with ("[^"]+"(?:, (?:and )?"[^"]+"| and "[^"]+")*) in (?:its|their) card names?"#) {
        return Some(Cond::All(quoted(&c[1]).into_iter().map(|n| count(Side::Me, Zone::Field, CardFilter { name_has: vec![n], ..Default::default() }, Cmp::Ge, 1)).collect()));
    }
    if p.is(r"all of your front row units are \[rest\]") { return Some(count(Side::Me, Zone::Field, CardFilter { front: Some(true), rest: Some(false), ..Default::default() }, Cmp::Eq, 0)); }
    if let Some(c) = p.m(r"the number of different (<[^<>]+>) unlocked this turn is (\w+) or (?:more|greater)\b") {
        let filter = CardFilter { groups: grouped(&c[1]), distinct: Some(Distinct::Names), ..Default::default() };
        return Some(Cond::Past { q: PastQuery { what: "unlocked", who: Some(Side::Me), filter, ..Default::default() }, cmp: Cmp::Ge, n: parse_num(&c[2])? });
    }
    if let Some(c) = p.m(r"this unit is (not )?boosted\b") { return Some(if c[1].is_empty() { Cond::SelfBoosted } else { not(Cond::SelfBoosted) }); }
    if let Some(c) = p.m(r"this unit is in (?:the |your )?(front|back) row\b") { return Some(myself(CardFilter { front: Some(c[1].eq_ignore_ascii_case("front")), ..Default::default() })); }
    if let Some(c) = p.m(r"the boosted unit's power is ([\d,]+) or greater\b") { return Some(Cond::EvBoosted { vg_only: false, filter: CardFilter { power_min: c[1].replace(',', "").parse().ok(), ..Default::default() } }); }
    if p.is(r"there is a locked card\b") { return Some(num([Side::Me, Side::Opp].map(|s| (s, Zone::Locked, CardFilter::default())).to_vec(), Counted::Cards, Cmp::Ge, 1)); }
    if let Some(c) = p.m(&format!(r"the number of locked cards is {} or more\b", NUM)) { return Some(num([Side::Me, Side::Opp].map(|s| (s, Zone::Locked, CardFilter::default())).to_vec(), Counted::Cards, Cmp::Ge, parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"your vanguard is \[?armed\]?(?: with {} or more cards)?", NUM)) {
        return Some(count(Side::Me, Zone::VC, CardFilter { under: Some(("arms".into(), if c[1].is_empty() { 1 } else { parse_num(&c[1])? })), ..Default::default() }, Cmp::Ge, 1));
    }
    if let Some(c) = p.m(r"the battle opponent's power is ([\d,]+) or (less|greater)\b") {
        let n = c[1].replace(',', "").parse().ok();
        let f = if c[2].eq_ignore_ascii_case("less") { CardFilter { power_max: n, ..Default::default() } } else { CardFilter { power_min: n, ..Default::default() } };
        return Some(Cond::Any(vec![Cond::All(vec![Cond::InBattle { boosting: false }, Cond::AttackedIs { who: Side::Opp, filter: f.clone() }]), Cond::All(vec![Cond::AttackedIs { who: Side::Me, filter: CardFilter { is_self: true, ..Default::default() } }, Cond::AttackerIs { who: Side::Opp, filter: f }])]));
    }
    if let Some(c) = p.m(r"your \((?:RC|VC/RC)\) has an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b") { return Some(num(vec![], Counted::Marks(Side::Me, c[1].to_lowercase()), Cmp::Ge, 1)); }
    if p.is(r"it (?:is )?\[?overdress\]?") && cached(r"^\s*,").is_match(p.s) { return Some(myself(CardFilter { states: vec!["overdress".into()], ..Default::default() })); }
    p.s = start;
    if p.is(r"all of your \(RC\) have rear-guards\b") { return Some(num(vec![], Counted::OpenOf(Side::Me, None), Cmp::Eq, 0)); }
    if p.is(r"(?:the attacking unit|your opponent's attacking unit) is not boosted\b") { return Some(Cond::Not(Box::new(count(Side::Opp, Zone::Field, CardFilter { booster: true, ..Default::default() }, Cmp::Ge, 1)))); }
    if p.is(r"you looked at your deck by (?:your|a) card's (?:ability|effects?)(?: this turn)?\b") { return Some(Cond::TurnDid("looked", true)); }
    if p.is(r"that unit is \[?stand\]?|that boosted unit is \[?stand\]?|the unit it boosted is \[?stand\]?") && ends(p) { return Some(Cond::EvCard(CardFilter { rest: Some(false), ..Default::default() })); }
    p.s = start;
    if p.is(r"(?:the revealed card|it|that card) is (?:the card you declared|the declared card|the card declared|a card of the declared (?:kind|type)|the declared type of unit)\b") { return Some(Cond::Declared); }
    if p.is(r"it was placed by your card's ability\b") && ends(p) { return Some(Cond::PlacedBy(Some(CardFilter::default()))); }
    p.s = start;
    if p.is(r"all of the cards in your bind have different card names from this (?:unit|card)\b") { return Some(count(Side::Me, Zone::Bind, CardFilter { same_name_as_self: true, ..Default::default() }, Cmp::Eq, 0)); }
    if let Some(c) = p.m(r"you put an? card (?:on (?:the )?(top|bottom) of your deck|into (?:your )?soul)\b") {
        if ends(p) { return Some(Cond::DidCards { verb: Some(match c[1].to_lowercase().as_str() { "top" => "top", "bottom" => "bottom", _ => "to soul" }), filter: Default::default(), n: 1, cmp: Cmp::Ge }); }
    }
    p.s = start;
    if p.is(r"an attack hit your vanguard ?(?:with )?") {
        p.s = &start[start.len() - p.s.len() - usize::from(start[..start.len() - p.s.len()].ends_with(' ')) - if start[..start.len() - p.s.len()].ends_with("with ") { 5 } else { 0 }..];
        let hit = Cond::TurnDid("vg hit", true);
        if p.is(r" this turn\b") { return Some(hit); }
        if let Some(c) = p.m(&format!(r"\s*with {} in (?:its|their) card names? this turn\b", NAMES)) {
            return Some(Cond::All(vec![hit, count(Side::Me, Zone::VC, CardFilter { name_has: quoted(&c[1]), ..Default::default() }, Cmp::Ge, 1)]));
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"the sum of your units' grades is {} or (greater|more|less)\b", NUM)) {
        return Some(num(vec![(Side::Me, Zone::Field, CardFilter::default())], Counted::GradeSum, if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, parse_num(&c[1])?));
    }
    if p.is(r"your damage has the same number of cards as your opponent's or more\b") { return Some(Cond::Versus { zone: Zone::Damage, cmp: Versus::MoreEq }); }
    if let Some(c) = p.m(r#"(?:your|the) world is not "?([A-Z][\w ]+?)"?(?:,|$)"#) {
        p.s = &start[start.len() - p.s.len() - usize::from(c[0].ends_with(','))..];
        return match c[1].to_lowercase().as_str() { "abyssal dark night" => Some(not(Cond::World(vec!["abyssal dark night"]))), "dark night" => Some(not(Cond::World(vec!["dark night"]))), "stray garden" => Some(not(Cond::World(vec!["stray garden"]))), _ => { p.s = start; None } };
    }
    if p.is(r"there are no other units in the same column as this unit\b|you have no other units in the same column(?: as this unit)?\b") { return Some(count(Side::Me, Zone::Field, CardFilter { other: true, same_column: true, ..Default::default() }, Cmp::Eq, 0)); }
    if let Some(c) = p.m(&format!(r"you have {} units\b", NUM)) { if ends(p) || p.s.starts_with(',') { return Some(count(Side::Me, Zone::Field, CardFilter::default(), Cmp::Eq, parse_num(&c[1])?)); } p.s = start; }
    if p.is(r"you \[?soul-blast(?:ed)?\]? an? ") { if let Some((f, _)) = filter(p) { if p.is(r" (?:for|to pay) this cost\b") { return Some(Cond::DidCards { verb: Some(paid_word("soul-blast")), filter: f, n: 1, cmp: Cmp::Ge }); } } p.s = start; }
    if p.is(r"you have an? ") {
        if let Some((a, ha)) = filter(p) { if p.is(r",? and an? ") { if let Some((b, hb)) = filter(p) { if ends(p) || p.s.starts_with(',') { if let (Some(za), Some(zb)) = (field_zone(ha), field_zone(hb)) { return Some(Cond::All(vec![count(Side::Me, za, a, Cmp::Ge, 1), count(Side::Me, zb, b, Cmp::Ge, 1)])); } } } } }
        p.s = start;
    }
    if let Some(c) = p.m(r"this unit is (not )?(?:in|on) (?:your |the )?(front|back) row (left|center|right)(?: column)?(?: \(RC\))?") {
        let f = c[2].eq_ignore_ascii_case("front");
        let at = match (f, c[3].to_lowercase().as_str()) { (true, "left") => "FL", (true, "right") => "FR", (false, "left") => "BL", (false, "center") => "BC", (false, _) => "BR", _ => { p.s = start; return None; } };
        let k = Cond::SelfMatches(CardFilter { circle: Some(at.into()), ..Default::default() });
        return Some(if c[1].is_empty() { k } else { not(k) });
    }
    if p.is(r"this card is in your gauge\b") { return Some(Cond::SelfOn(vec![Zone::Gauge])); }
    if let Some(c) = p.m(r"(?:that unit|it|that card) is (not )?your opponent's (?:rear-guard|unit|card)\b") {
        let k = Cond::Picked(CardFilter { theirs: Some(true), ..Default::default() });
        return Some(if c[1].is_empty() { k } else { not(k) });
    }
    if p.is(r"all of your units are in (?:the )?\[?harmony\]?(?: state)?\b") {
        return Some(not(Cond::Any(vec![count(Side::Me, Zone::Field, CardFilter { not_states: vec!["harmony".into()], ..Default::default() }, Cmp::Ge, 1)])));
    }
    if p.is(r"a vanguard is being attacked\b") { return Some(Cond::AttackingVanguard); }
    if p.is(r"(?:that|the|this unit's) attack hit a vanguard\b") { return Some(Cond::All(vec![Cond::AttackHit(true), Cond::AttackingVanguard])); }
    if let Some(c) = p.m(r"you \[?soul-blast\]? an? ") {
        let _ = c;
        if let Some((f, _)) = filter(p) { if p.is(r" for this cost\b") { return Some(Cond::DidCards { verb: Some(paid_word("soul-blast")), filter: f, n: 1, cmp: Cmp::Ge }); } }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"your \(VC\) has {} or (more|less) (force|accel|protect) markers\b", NUM)) { return Some(num(vec![], Counted::Marks(Side::Me, format!("{}@vc", c[3].to_lowercase())), if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"your opponent has {} or (more|less) open \(RC\)", NUM)) { return Some(num(vec![], Counted::OpenOf(Side::Opp, None), if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, parse_num(&c[1])?)); }
    if p.is(r"all (?:of your )?other rear-guards in the same row as this unit have different card names from this unit\b") { return Some(Cond::RowUnique); }
    if let Some(c) = p.m(r"(?:this unit|it) (?:gets?|got) power\+([\d,]+)(?: or (?:more|greater) by this effect| or (?:more|greater)| by this effect)\b") { return Some(num(vec![], Counted::Gained, Cmp::Ge, c[1].replace(',', "").parse::<usize>().ok()? / 1000)); }
    if let Some(c) = p.m(r"this unit's shield is ([\d,]+) or (?:greater|more)\b") { return Some(num(vec![], Counted::SelfShield, Cmp::Ge, c[1].replace(',', "").parse::<usize>().ok()? / 1000)); }
    if p.is(r"this unit was placed over your unit\b") { return Some(Cond::EvOver(CardFilter::default())); }
    if p.is(r"your opponent's rear-guard was not put into soul\b") { return Some(Cond::DidVerb("to soul", false)); }
    if p.is(r"this unit is in the center column\b") { return Some(Cond::SelfMatches(CardFilter { middle_column: true, ..Default::default() })); }
    if p.is(r"this unit is in the \[mental pollution\] state\b") { return Some(Cond::SelfMatches(CardFilter { states: vec!["mental pollution".into()], ..Default::default() })); }
    if p.is(r"you did not use an? \[?divine skill\]? (?:during )?this fight\b") { return Some(Cond::Not(Box::new(Cond::UsedDivine))); }
    if p.is(r"you persona rode (?:during )?this fight\b") { return Some(Cond::PersonaThisFight); }
    if p.is(r"your opponent persona rode (?:this|that) turn\b") { return Some(Cond::Past { q: PastQuery { what: "persona rode", who: Some(Side::Opp), ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if let Some(c) = p.m(r#"your (opponent's )?vanguard has "?(twin|triple) drive!*"?"#) {
        return Some(count(if c[1].is_empty() { Side::Me } else { Side::Opp }, Zone::VC, CardFilter { states: vec![c[2].to_lowercase()], ..Default::default() }, Cmp::Ge, 1));
    }
    if p.is(r"you have a vanguard with \[?divine skill\]?") { return Some(count(Side::Me, Zone::VC, CardFilter { words: vec!["divine skill".into()], ..Default::default() }, Cmp::Ge, 1)); }
    if let Some(c) = p.m(r"you (did not )?(?:ride|rode) from (?:the |your )?ride deck this turn\b") {
        return Some(Cond::Past { q: PastQuery { what: "put", who: Some(Side::Me), from: vec!["ridedeck"], to: vec!["VC"], ..Default::default() }, cmp: if c[1].is_empty() { Cmp::Ge } else { Cmp::Eq }, n: usize::from(c[1].is_empty()) });
    }
    if let Some(c) = p.m(r#"you do not have any cards in your crest zone other than "([^"]+)""#) { return Some(count(Side::Me, Zone::Crest, CardFilter { not_names: vec![low(&c[1])], ..Default::default() }, Cmp::Eq, 0)); }
    if let Some(c) = p.m(&format!(r"the number of times you played an order with the same card name as this card this turn is {}( or more)?", NUM)) {
        return Some(Cond::Past { q: PastQuery { what: "played", who: Some(Side::Me), filter: CardFilter { same_name_as_self: true, ..Default::default() }, ..Default::default() }, cmp: if c[2].is_empty() { Cmp::Eq } else { Cmp::Ge }, n: parse_num(&c[1])? });
    }
    let never = |q: PastQuery| Some(not(Cond::Past { q: PastQuery { who: Some(Side::Me), ..q }, cmp: Cmp::Ge, n: 1 }));
    if let Some(c) = p.m(r"you did not put an? (persona shield|quick shield) ticket into (?:your )?hand this turn\b") {
        return never(PastQuery { what: "put", filter: CardFilter { names: vec![c[1].to_lowercase()], ..Default::default() }, to: vec!["hand"], ..Default::default() });
    }
    if p.is(r"you did not ride with a card's ability this turn\b") { return never(PastQuery { what: "put", to: vec!["VC"], by: PastBy::Effect, ..Default::default() }); }
    if p.is(r"you did not look at the deck by the ability of another card with the same card name as this (?:card|unit) this turn\b") {
        return never(PastQuery { what: "looked", filter: CardFilter { other: true, same_name_as_self: true, ..Default::default() }, ..Default::default() });
    }
    if let Some(c) = p.m(r#"you did not counter-charge from the ability of "([^"]+)" this turn\b"#) {
        return never(PastQuery { what: "counter-charged", filter: CardFilter { names: vec![low(&c[1])], ..Default::default() }, ..Default::default() });
    }
    if let Some(c) = p.m(r"you did not put an? (persona shield|quick shield) ticket into (?:your )?hand by the ability of a card with the same card name as this card this fight\b") { return Some(not(Cond::GotTicket(c[1].to_lowercase()))); }
    if p.is(r"(?:you have )?one or more units each in the \[?overdress\]? state and the \[?xoverdress\]? state\b") {
        return Some(Cond::All(["overdress", "xoverdress"].map(|s| count(Side::Me, Zone::Field, CardFilter { states: vec![s.into()], ..Default::default() }, Cmp::Ge, 1)).to_vec()));
    }
    None
}

pub(super) fn tail(p: &mut P, f: &mut CardFilter) -> bool {
    if let Some(c) = p.m(r"\s+in (?:the )?\[?(zombie|deal)\]? state\b") { f.states.push(c[1].to_lowercase()); return true; }
    if let Some(c) = p.m(r"\s+with(out)? (?:an?|any) cradle markers?\b") { if c[1].is_empty() { f.states.push("cradle".into()); } else { f.not_states.push("cradle".into()); } return true; }
    if p.is(r"\s+with the (?:declared grade|same grade as the (?:declared grade|grade (?:you )?declared(?: for this (?:effect|ability))?))\b") { f.declared = true; return true; }
    if p.is(r"\s+in (?:the )?\[mental pollution\] state\b") { f.states.push("mental pollution".into()); return true; }
    if let Some(c) = p.m(r"\s+(?:that (?:was|were) )?placed from (?:your |the )?(drop|soul|deck|hand|bind)(?: zone)? this turn\b") { f.placed = Some(0); f.placed_from = zone_word(&c[1]); return true; }
    if let Some(c) = p.m(r"\s+other than (?:an? )?\[(critical|draw|heal|front|stand|over)\] triggers?(?: units?)?\b") { f.not_triggers.push(match c[1].to_lowercase().as_str() { "heal" => TriggerType::Heal, "over" => TriggerType::Over, "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, "stand" => TriggerType::Stand, _ => TriggerType::Front }); return true; }
    if f.attacked && p.is(r"\s+by an? rear-guard\b") { f.attacker_rg = true; return true; }
    if p.is(r"\s+(?:with|and) (?:a )?different card names? from your vanguard\b") { f.not_vg_name = true; return true; }
    if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their) different card names? from your vanguard\b", NAMES)) { f.name_has = quoted(&c[1]); f.not_vg_name = true; return true; }
    if let Some(c) = p.m(r"\s+with the \[?(overdress|xoverdress|friend|powerful)\]? or \[?(overdress|xoverdress|friend|powerful)\]? ability\b") {
        for w in [&c[1], &c[2]] { f.any_of.push(CardFilter { words: vec![w.to_lowercase()], ..Default::default() }); }
        return true;
    }
    { let at = p.s; if p.is(r"\s+with the same card names? as any of your ") { if let Some((g, h)) = filter(p) { if matches!(h, Head::Unit | Head::Rear | Head::Van) { f.name_of = Some(Box::new(g)); return true; } } p.s = at; } }
    if p.is(r"\s+that boosted (?:for|in|during) (?:that|this) battle\b") { f.booster = true; return true; }
    let at = p.s;
    if let Some(c) = p.m(r"\s+with grade (\d) or (\d)\b") { let (a, b) = (c[1].parse::<i32>().ok(), c[2].parse::<i32>().ok()); if let (Some(a), Some(b)) = (a, b) { if a + 1 == b { f.grade_min = Some(a); f.grade_max = Some(b); return true; } } p.s = at; return false; }
    if p.is(r"\s+with the \[?retry\]? ability\b") { f.states.push("retry".into()); return true; }
    false
}

/// More of what a card says about itself.
pub(super) fn own_rule(p: &mut P, stride: bool) -> Option<SelfWhat> {
    let start = p.s;
    let r = own_rule_inner(p, stride);
    if r.is_none() { p.s = start; }
    r
}

/// "You may pay "..." as the cost for [Stride]", "The cost for this card's [Stride] may also be paid with "...""
fn pays_stride(p: &mut P) -> Option<SelfWhat> {
    if p.is(r"this card may \[stride\] without paying the \[stride\] cost") { return Some(SelfWhat::FreeStride); }
    if p.is(r"you may \[stride\] without paying the \[stride\] cost") { return Some(SelfWhat::StrideWay(stride_words("", "", false))); }
    if let Some(c) = p.m(r"this card may be discarded as (?:an? )?grade (\d+) while (?:you are )?paying the cost for \[stride\]") { return Some(SelfWhat::StrideAs(c[1].parse().ok()?)); }
    let start = p.s;
    let mut nameless = false;
    let (cost, of, both) = if let Some(c) = p.m(r#"(?:the cost for this card's \[stride\] may also be paid with|you may pay with) "([^\n]+)""#) { (c[1].to_string(), String::new(), false) }
        else if let Some(c) = p.m(r#"you may pay "([^\n]+)" as the cost for \[stride\], if no card name is specified for that cost"#) { nameless = true; (c[1].to_string(), String::new(), false) }
        else if let Some(c) = p.m(r#"you may pay "([^\n]+)" as the cost for \[stride\]( and \[ultimate stride\])?(?: of your ([^.\n]+))?"#) { (c[1].to_string(), c[3].to_string(), !c[2].is_empty()) }
        else if p.is(r"you may put this card into your drop as the cost for \[stride\]") { ("put this card into your drop".into(), String::new(), false) }
        else { return None; };
    let words = format!("{}{}", stride_words(&cost, &of, both), if nameless { "n" } else { "" });
    if super::stride_way(&words).is_none() { p.s = start; return None; }
    Some(SelfWhat::StrideWay(words))
}

/// What `textparse::stride_way` reads again.
pub(super) fn stride_words(cost: &str, of: &str, ultimate: bool) -> String {
    let (cost, less) = match cached(r"(?i)\.\s*(this cost is reduced by .+)$").captures(cost) { Some(c) => (cost[..c.get(0).unwrap().start()].to_string(), c[1].to_string()), None => (cost.to_string(), String::new()) };
    // "[Counter-Blast 1 & choose ..." without the bracket that closes it
    let cost = cached(r"\[([^\[\]]+)\](-cards? with )").replace_all(&cost, "$1$2").into_owned();
    // a name in quotes within quotes
    let cost = cached(r"(^|[ (])'([^'\n]+)'([ ,.)]|$)").replace_all(&cost, "$1\"$2\"$3").into_owned();
    let cost = if cost.starts_with('[') && cost.matches('[').count() > cost.matches(']').count() { cost[1..].to_string() } else { cost };
    format!("{}|{}|{}|{}", cost.trim(), of.trim(), less.trim(), if ultimate { "u" } else { "" })
}

fn own_rule_inner(p: &mut P, stride: bool) -> Option<SelfWhat> {
    const ME: &str = r"(?:(?:this (?:card|unit)|it) )?";
    if let Some(w) = pays_stride(p) { return Some(w); }
    let start = p.s;
    if let Some(c) = p.m(r"while (?:you are )?paying the cost of your? ?(?:an? )?(G unit [^.\n]+?) for \[stride\], this (?:card|unit) may be discarded as (?:an? )?grade (\d+)").or_else(|| p.m(r"while (?:you are )?paying the cost of an? (G unit [^.\n]+?) for \[stride\], this (?:card|unit) may be discarded as (?:an? )?grade (\d+)")) {
        let mut q = P::new(&c[1]);
        if let Some((f, _)) = filter(&mut q).filter(|_| q.done()) { return Some(SelfWhat::StrideAsFor(c[2].parse().ok()?, Box::new(f))); }
        p.s = start; return None;
    }
    if stride {
        if let Some(c) = p.m(&format!(r"{}gets grade ?\+(\d+)", ME)) { return Some(SelfWhat::StrideGrade(c[1].parse().ok()?)); }
        if let Some(c) = p.m(&format!(r"{}may be discarded as (?:an? )?grade (\d+)", ME)) { return Some(SelfWhat::StrideAs(c[1].parse().ok()?)); }
        return None;
    }
    // "When this unit would be retired for the cost of ..., it may be regarded as retiring two units."
    if let Some(c) = p.m(r"when this (?:card|unit) would be (retired|discarded(?: from (?:your )?hand)?|put into (?:your )?soul|\[?soul-blast\]?) for (?:the cost of )?(?:the ability of )?your ") {
        let how = match c[1].to_lowercase().chars().next()? { 'r' => "retire", 'd' => "discard", 'p' => "soul", _ => "blast" };
        let (mut vg, mut by) = (false, None);
        if !p.is(r"card's (?:cost|ability)") {
            if p.is(r"vanguard's ability") { vg = true; } else {
                let (f, h) = filter(p)?;
                p.is(r"'s ability");
                vg = h == Head::Van;
                by = Some(f);
            }
        }
        let c = p.m(&format!(r",? (?:it may be regarded as (?:retiring|putting|discarding) {n} (?:rear-guards|units|cards)|you may (?:retire|discard|put|\[?soul-blast\]?) it as {n} (?:rear-guards|units|cards))", n = NUM))?;
        let n = parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })?;
        return Some(SelfWhat::Counts { how, n, vg, by });
    }
    if p.is(&format!(r"{}cannot be ridden\b", ME)) && ends(p) { return Some(SelfWhat::NoRide); }
    if p.is(&format!(r"{}can only be called to (?:the |your )?back row center \(RC\)", ME)) { return Some(SelfWhat::OnlyOn { center: true, mark: None, token: false, effects: true }); }
    if let Some(c) = p.m(&format!(r"{}cannot be normal called to (?:an? )?\(RC\) without (?:any |a )?(\w+) markers?", ME)) { return Some(SelfWhat::OnlyOn { center: false, mark: Some(c[1].to_lowercase()), token: false, effects: false }); }
    if p.is(&format!(r"{}cannot be normal called to (?:an? )?\(RC\) without a token unit", ME)) { return Some(SelfWhat::OnlyOn { center: false, mark: None, token: true, effects: false }); }
    if p.is(&format!(r"{}cannot be normal called(?: to (?:an? )?\(RC\))?(?: from hand)?", ME)) && ends(p) { return Some(SelfWhat::NoNormalCall); }
    None
}
