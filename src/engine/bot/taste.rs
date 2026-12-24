//! What the bot's instinct goes by, as numbers. The measure is a card: 1.0 is an ordinary card in
//! hand. `arena::tests::tune` finds better values: it changes one of them, lets the bot play
//! thousands of matches against itself, and keeps what wins more.
use crate::cards::Format;

macro_rules! taste {
    ($($(#[$doc:meta])* $name:ident = $s:expr, $p:expr;)*) => {
        #[derive(Debug, Clone)]
        pub struct Taste { $($(#[$doc])* pub $name: f32,)* }
        /// The numbers for Standard and for Premium.
        pub static TASTES: [Taste; 2] = [Taste { $($name: $s,)* }, Taste { $($name: $p,)* }];
        #[cfg(test)]
        pub type Knob = (&'static str, fn(&mut Taste) -> &mut f32);
        #[cfg(test)]
        pub const KNOBS: &[Knob] = &[$((stringify!($name), |t| &mut t.$name),)*];
    };
}

taste! {
    // ---- damage: what it costs to be so many points away from losing
    left1 = 5.822, 4.106;
    left2 = 3.775, 2.853;
    left3 = 2.263, 1.846;
    left4 = 0.923, 1.011;
    left5 = 0.411, 0.536;

    // ---- the same for the damage of the other side
    hit1 = 4.713, 4.307;
    hit2 = 3.122, 3.142;
    hit3 = 1.8, 2.01;
    hit4 = 1.034, 1.161;
    hit5 = 0.37, 0.437;
    /// an attack that would win the match has to be stopped, whatever it costs
    press = 0.406, 0.393;

    // ---- a card in hand
    card = 0.317, 0.29;
    /// for 10000 of shield, without damage
    shield = 0.128, 0.031;
    /// and more with every point of damage
    danger = 0.084, 0.034;
    sentinel = 0.462, -0.103;
    sentinel_danger = 0.164, 0.073;
    order = 0.163, 0.337;
    /// it can still be ridden: as the next grade, or later
    ride_next = 2.6, 1.544;
    ride_later = 1.3, 1.417;
    ride_again = 0.859, 1.3;
    /// the second one of a grade
    ride_spare = 0.211, 0.349;
    /// a body to attack or boost with
    body = 0.124, 0.084;
    /// for 10000 of power
    body_power = 0.223, 0.176;
    body_text = 0.011, -0.002;
    heal = 0.45, 0.287;
    stride = 0.25, 0.169;
    /// a trigger unit
    trigger = 0.271, 0.234;
    /// a card that cannot guard
    blank = 0.083, -0.168;
    /// every card if there are few, and if there are many
    few = 0.161, 0.268;
    many = -0.228, -0.095;

    // ---- a unit on the table
    unit = 0.278, 0.262;
    unit_front = 0.135, 0.398;
    unit_back = 0.239, 0.42;
    unit_text = -0.024, 0.005;
    unit_critical = 0.4, 0.4;

    // ---- what it costs the other side to stop an attack that needs so many 5000s of shield
    stop1 = 0.404, 0.578;
    stop2 = 1.057, 1.057;
    stop3 = 1.152, 1.266;
    stop4 = 1.681, 1.435;
    stop5 = 1.805, 1.52;
    stop6 = 1.836, 1.77;
    stop7 = 2.276, 2.015;

    // ---- costs
    cb = 0.378, 0.221;
    sb = 0.132, 0.099;
    eb = 0.086, 0.1;
    rest = 0.47, 0.509;

    // ---- what effects bring
    draw = 0.791, 0.737;
    fetch = 0.515, 0.735;
    remove = 0.8, 0.792;
    stand = 1.2, 1.2;
    critical = 0.8, 0.8;
    drive = 0.822, 0.8;
    power = 0.234, 0.252;
    call = 0.568, 0.514;
    wall = 1.413, 1.381;
    hard_to_guard = 0.7, 0.674;
    charge = 0.29, 0.3;
    soul = 0.07, 0.046;
    nothing_known = 0.351, 0.314;

    // ---- attacks
    /// an interceptor counts as so much of a card in hand
    cutter = 0.421, 0.399;
    /// how much of its hand the other side can guard with
    afford = 0.964, 0.83;
    rear = 0.695, 0.599;
    /// a trigger may still help an attack that is too weak
    hope = 0.236, 0.271;
    /// the vanguard rather than another unit
    aim_vc = 0.207, 0.051;
    aim_on_hit = 0.3, 0.277;
    /// what an attack brings if it hits: it is stopped more often then
    hit_too = 0.3, 0.3;
    /// the order of attacks: one rear-guard before the vanguard, if another one is left after it
    opening = 3.484, 3.572;
    leader = 2.165, 2.369;
    strike = 1.65, 1.92;
    strike_worth = 0.974, 0.764;
    /// what abilities would bring more of if this attack came after the others
    patience = 1.0, 1.0;
    idle = -0.05, -0.05;
    feint = 0.016, 0.097;

    // ---- rides
    stride_now = 1.0, 1.0;
    /// with only a few cards left in the deck
    last_stride = 3.0, 3.0;
    /// the same grade again: as a Persona Ride, for the gift, or only for another vanguard
    persona = 1.687, 2.0;
    new_gift = 0.8, 0.58;
    again = -0.618, -0.674;
    old_vanguard = 1.043, 1.077;

    // ---- circles
    /// what a marker adds to the attacks from there
    marker = 0.4, 0.4;

    // ---- calls
    /// what a stronger column brings in the turns after this one
    later = 0.158, -0.209;
    /// the same if it has to wait for the other side's turn first
    wait = 0.014, 0.079;
    on_table = 0.496, 0.535;
    on_place = 0.468, 0.41;
    /// abilities that only work on certain circles, on one of those
    suits = 0.5, 0.5;
    /// another card in hand can come behind it
    joined = 0.731, 0.775;
    wrong_row = 0.042, 0.097;
    /// a card with intercept can guard from the front row as well as from the hand, nearly
    interceptor = 0.652, 0.678;
    /// a unit that has to go for this one, compared with one that is lost in battle
    replace = 1.0, 0.908;
    /// every rear-guard that is missing for a full front and a booster
    few_units = 0.0, 0.0;
    /// behind an empty circle
    lonely = 0.161, 0.076;
    /// before the first turn is over nobody attacks
    first_turn = -0.216, -0.296;
    swap = -0.042, -0.015;
    /// a card from an effect comes for free; what else it brings
    free_body = 0.15, 0.221;
    free_power = 0.37, 0.296;

    // ---- guarding
    /// every further card against the same attack
    crowd = 0.112, 0.238;
    /// losing a unit that intercepts, compared with losing it for nothing
    intercept = 1.385, 1.132;
    perfect = 1.595, 1.111;
    on_hit = 0.474, 0.315;
    /// letting an attack through
    let_go = 0.133, 0.138;
    /// using an ability at all
    use_it = -0.016, -0.011;
}

/// The numbers for this format.
pub fn of(f: Format) -> &'static Taste { &TASTES[usize::from(f == Format::Premium)] }

thread_local! { static NOW: std::cell::Cell<&'static Taste> = const { std::cell::Cell::new(&TASTES[0]) }; }
pub fn taste() -> &'static Taste { NOW.with(|n| n.get()) }
/// Which numbers count for the next decision.
pub fn wear(t: &'static Taste) { NOW.with(|n| n.set(t)); }
