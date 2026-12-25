//! Trading posts and caravans.
//!
//! Majesty2.exe (docs/gameplay.md 7.3.6, 7.4.3):
//!
//! * The trading post's `entityspawner` (keep_population.inc: `count 1 1`,
//!   `secCrowdPeriod 135 135`, `crowdMembership "mks_caravan"`) sends a
//!   crowd every period; EntitySpawner 0x68ca70 puts each member at the
//!   building's door (0x5441b0) with the building's nationality, then
//!   notify 0x4b runs CaravanBehaviour slot 21 (0x4e8d70) once.
//! * 0x4e8d70 (game mode only): the first building of the scene list of the
//!   caravan's kingdom with class `market`, else the first `castle`;
//!   `d = f32(sqrt(dx² + dy²))` from the caravan; money = the first
//!   `set/caravans.set` row with `d < distance` (0 beyond 500 or with no
//!   target), given to the caravan's tax card (GiveMoney 0x718280: the
//!   caravan has only a tax card, so all of it).
//! * CaravanBehaviour StartWork 0x4e8cf0: PayDuty {is_die 1, [market]},
//!   else PayDuty {1, [castle]}, else notify 0x4d (removed). The tax card's
//!   SatietyBarrier is 0, so PayDuty starts at once; at the door the card
//!   goes into the building's cash machine (a castle's or guard tower's
//!   into the treasury, others into the building's tax account, which
//!   taxers collect) and, is_die, the caravan is removed.
//!
//! [I]: the crowd's first period runs from the post's completion (the
//! spawner's own start time was not read); count and period use their
//! minimum (shipped min = max, so no draw is made).

use m2_sdl::{Node, Value};

use super::{Id, World};

/// The `entityspawner` component of a def.
#[derive(Debug, Clone, PartialEq)]
pub struct Crowd {
    pub count: u32,
    /// Seconds between crowds.
    pub period: f32,
    pub members: Vec<String>,
}

impl Crowd {
    pub fn from_node(n: &Node) -> Option<Crowd> {
        let first = |k: &str| n.children().find(|c| c.name.eq_ignore_ascii_case(k)).and_then(|c| c.value(0)).and_then(Value::as_f64);
        let members: Vec<String> = n
            .children()
            .filter(|c| c.name.eq_ignore_ascii_case("crowdMembership"))
            .flat_map(|c| c.values().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>())
            .collect();
        if members.is_empty() {
            return None;
        }
        Some(Crowd { count: first("count").unwrap_or(1.0).max(0.0) as u32, period: first("secCrowdPeriod").unwrap_or(0.0) as f32, members })
    }
}

impl World {
    /// Crowd spawners of built, living buildings.
    pub(super) fn crowds(&mut self, now: i64) {
        let ids: Vec<Id> = self.ents.iter().filter(|(_, e)| e.def.crowd.is_some() && e.alive && !e.in_build && e.kingdom.is_some()).map(|(i, _)| *i).collect();
        self.heroes.crowds.retain(|id, _| self.ents.get(id).is_some_and(|e| e.alive));
        for id in ids {
            let crowd = self.ents[&id].def.crowd.clone().unwrap();
            let period = (crowd.period as f64 * 1000.0).round() as i64;
            let next = *self.heroes.crowds.entry(id).or_insert(now + period);
            if now < next {
                continue;
            }
            self.heroes.crowds.insert(id, now + period.max(1));
            let e = &self.ents[&id];
            let (k, at) = (e.kingdom, e.door.unwrap_or(e.pos));
            for _ in 0..crowd.count {
                for m in &crowd.members {
                    if let Some(u) = self.spawn_unit_at(m, at, k, None) {
                        self.caravan_income(u);
                    }
                }
            }
        }
    }

    /// 0x4e8d70 for a new caravan: its tax card gets the distance money.
    pub fn caravan_income(&mut self, id: Id) -> f32 {
        let Some(e) = self.ents.get(&id) else { return 0.0 };
        if e.unit.as_ref().and_then(|u| u.class) != Some(m2_game::tasks::framework::BehaviourClass::Caravan) {
            return 0.0;
        }
        let (k, pos) = (e.kingdom, e.pos);
        let first = |tag: &str| self.ents.values().find(|b| b.alive && b.kind == super::Kind::Building && b.kingdom.is_some() && b.kingdom == k && b.has_class(tag)).map(|b| b.pos);
        let Some(to) = first("market").or_else(|| first("castle")) else { return 0.0 };
        // x87: the differences and squares stay in the register.
        let (dx, dy) = (to.x as f64 - pos.x as f64, to.y as f64 - pos.y as f64);
        let d = (dx * dx + dy * dy).sqrt() as f32;
        let money = m2_game::behaviour::data::caravan_income(&self.heroes.c.caravans, d);
        // GiveMoney: the caravan has only its tax card.
        self.give_money(id, money);
        if let Some(e) = self.ents.get_mut(&id) {
            // 0x4e8d70 ends with sound event 0x11 (caravan_exited).
            let ev = super::Event::Caravan { kingdom: e.kingdom, at: [e.pos.x, e.pos.y, e.z], arrived: false };
            self.events.push(ev);
        }
        money
    }
}
