//! Mission scripting: the map's triggers (`helper/triggers`) and quests
//! (`helper/quests`), parsed into conditions and command lists, and the
//! runner that polls them and plays their actions (see `docs/missions.md`).
//!
//! Engine split, as in the game:
//!
//! * scene.dll owns the trigger engine (`xHelper::eTrigger`, polled every
//!   0.25 s by `eTriggers::Quant` 0x100d7850) and the script items
//!   (`eScriptCondition`, `eScriptCommands`). A condition stores its first
//!   enabled child only (`eScriptCondition::Store` 0x100ed270), `"1"` when
//!   it has none.
//! * Majesty2.exe registers the game's terms and commands
//!   (`Game::TriggerSystem::SC_*`), compiles them to xScript atoms
//!   (`{SC_Annihilation ...}`, `{Win_Mission ...}`, `{sc_delay_days ...}`)
//!   and runs the quests (`Game::SC_Quest`, quant 0x669310, polled every
//!   0.25 s by 0x6675b0).
//!
//! This module holds what is the same for every world: the data model, the
//! trigger and quest state machines, the command interpreter with its
//! delays and loops. What a term or an action means for the world (who is
//! in a zone, spawning, gold) goes through [`run::MissionWorld`].

pub mod run;

use m2_sdl::{Node, Value};

/// A term's or action's `{properties ...}`, keys lower-cased.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Props(pub Vec<(String, Option<Value>)>);

impl Props {
    fn parse(n: Option<&Node>) -> Props {
        let Some(n) = n else { return Props::default() };
        Props(
            n.children()
                .map(|c| (c.name.to_ascii_lowercase(), c.value(0).cloned()))
                .collect(),
        )
    }
    fn get(&self, key: &str) -> Option<&(String, Option<Value>)> {
        self.0.iter().find(|(k, _)| k == key)
    }
    /// A property as text (numbers are formatted), trimmed.
    pub fn str(&self, key: &str) -> Option<String> {
        match self.get(key)?.1.as_ref()? {
            Value::Str(s) | Value::Word(s) => Some(s.trim().to_owned()),
            Value::Int(i) => Some(i.to_string()),
            Value::Float(f) => Some(f.to_string()),
        }
    }
    pub fn num(&self, key: &str) -> Option<f64> {
        let v = self.get(key)?.1.as_ref()?;
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    }
    /// A flag such as `{full_health}` (present, without a value) or `{x 1}`.
    pub fn flag(&self, key: &str) -> bool {
        match self.get(key) {
            Some((_, None)) => true,
            Some((_, Some(v))) => v.as_f64().map(|f| f != 0.0).unwrap_or_else(|| {
                let s = v.as_str().unwrap_or("");
                !(s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false") || s == "0")
            }),
            None => false,
        }
    }
    /// `on`/`off` style switch; `default` when absent.
    pub fn on(&self, key: &str, default: bool) -> bool {
        match self.str(key) {
            Some(s) => {
                !(s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false") || s == "0")
            }
            None => default,
        }
    }
    /// A space-separated list property (`{Kingdoms "player enemy"}`, `{zones "r1 r2"}`).
    pub fn list(&self, key: &str) -> Vec<String> {
        self.str(key)
            .map(|s| s.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

/// A leaf condition: `Arrival`, `Annihilation`, `Building exist` ...
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Term {
    /// Lower-cased head (`arrival`, `mission start`).
    pub name: String,
    pub props: Props,
    /// `{inverse}`: the term's result is negated (the `{! ...}` the game
    /// compiles around an inverted term, 0x6fd0c0).
    pub inverse: bool,
    /// The term's number in its script, in parse order. Copies of an action
    /// list (an `If` body run again, a trigger fired again) keep it, so
    /// state kept per script term (the `Counter days` start day) stays with
    /// the term, and a script parsed again for a load numbers it the same.
    #[serde(default)]
    pub uid: u32,
}

thread_local! {
    /// The next [`Term::uid`]; [`MissionScript::parse`] starts it at 0.
    static NEXT_TERM: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn next_term_uid() -> u32 {
    NEXT_TERM.with(|c| {
        let v = c.get();
        c.set(v.wrapping_add(1));
        v
    })
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Cond {
    True,
    False,
    And(Vec<Cond>),
    Or(Vec<Cond>),
    Not(Box<Cond>),
    Term(Term),
}

/// One command of an action list.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Cmd {
    /// `{"delay" s}`: wait game seconds.
    Delay(f64),
    /// `{"delay_days" d}`: wait game days (`SC_DaysDelay`, 0x6eb5f0).
    DelayDays(f64),
    If {
        cond: Cond,
        body: Vec<Cmd>,
    },
    While {
        cond: Cond,
        body: Vec<Cmd>,
    },
    /// `{"entity.for_each" {selector ...} body}`: the body once per selected
    /// entity, which is the body's `script` entity.
    ForEach {
        selector: Node,
        body: Vec<Cmd>,
    },
    /// `{"Rnd_command" a b c}`: one of the children, picked at random.
    Rnd(Vec<Cmd>),
    /// `{"con" "text"}`: a console line.
    Con(String),
    Action(Action),
}

/// A game command (`Spawn`, `Message box`, `Win mission` ...).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Action {
    /// Lower-cased head.
    pub name: String,
    pub props: Props,
    /// Bare values after the head (`{"entity.spawn" "lose_fx"}`).
    pub args: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trigger {
    pub name: String,
    /// `{disabled}` (or the editor's `{## name}` comment-out).
    pub disabled: bool,
    /// `{autoreset}`: re-evaluated every poll, on while the condition holds.
    pub autoreset: bool,
    pub cond: Cond,
    pub actions: Vec<Cmd>,
}

/// Quest state, `Game::SC_Quest` +0xc (`QuestState` enum: Active 0,
/// Victory 1, Defeat 2).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestState {
    Active,
    Victory,
    Defeat,
}

impl QuestState {
    pub fn parse(s: &str) -> Option<QuestState> {
        match s.trim().to_ascii_lowercase().as_str() {
            "active" => Some(QuestState::Active),
            "victory" => Some(QuestState::Victory),
            "defeat" => Some(QuestState::Defeat),
            _ => None,
        }
    }
}

/// `quest_data`: what the quest log shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuestData {
    pub title: String,
    pub description: String,
    /// `Main` or `Additional`.
    pub main: bool,
    pub kingdom: String,
    pub counter_text: String,
    /// `none`, `tags`, `days`, `raw`.
    pub counter_type: String,
    pub tag: String,
    /// `{raw a b ...}` of a raw counter.
    pub raws: Vec<String>,
    pub count: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quest {
    pub name: String,
    pub disabled: bool,
    pub state: QuestState,
    pub launch: Cond,
    pub victory: Cond,
    pub defeat: Cond,
    pub on_victory: Vec<Cmd>,
    pub on_defeat: Vec<Cmd>,
    pub data: QuestData,
}

/// Everything a map scripts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissionScript {
    pub triggers: Vec<Trigger>,
    pub quests: Vec<Quest>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("line {line}: {msg}")]
pub struct ScriptError {
    pub line: u32,
    pub msg: String,
}

fn err(n: &Node, msg: impl Into<String>) -> ScriptError {
    ScriptError {
        line: n.line,
        msg: msg.into(),
    }
}

/// `{## "name" ...}` is the editor's commented-out item: the head is `##`
/// and the item's name is its first value.
fn commented(n: &Node) -> bool {
    n.name == "##"
}

/// The item's name: the head, or the value after `##`.
fn item_name(n: &Node) -> String {
    if commented(n) {
        n.value(0).and_then(Value::as_str).unwrap_or("").to_owned()
    } else {
        n.name.clone()
    }
}

/// Children that are script items (enabled), in order.
fn items(n: &Node) -> impl Iterator<Item = &Node> {
    n.children().filter(|c| !commented(c))
}

const COND_SKIP: [&str; 1] = ["properties"];

fn parse_cond_item(n: &Node) -> Result<Cond, ScriptError> {
    let name = n.name.to_ascii_lowercase();
    let subs = || items(n).filter(|c| !COND_SKIP.iter().any(|k| c.name.eq_ignore_ascii_case(k)));
    Ok(match name.as_str() {
        "true" => Cond::True,
        "false" => Cond::False,
        "and" => Cond::And(subs().map(parse_cond_item).collect::<Result<_, _>>()?),
        "or" => Cond::Or(subs().map(parse_cond_item).collect::<Result<_, _>>()?),
        "not" => Cond::Not(Box::new(match subs().next() {
            Some(c) => parse_cond_item(c)?,
            None => Cond::True,
        })),
        _ => {
            if !n.quoted_name {
                return Err(err(n, format!("unexpected condition item {:?}", n.name)));
            }
            let props = Props::parse(n.child("properties"));
            let inverse = props.flag("inverse");
            Cond::Term(Term {
                name,
                props,
                inverse,
                uid: next_term_uid(),
            })
        }
    })
}

/// A `{condition ...}` block: its first enabled child, true when empty
/// (`eScriptCondition::Store`, scene.dll 0x100ed270).
/// A quest condition: false when absent or empty (see [`Quest`]'s loader).
fn quest_condition(block: Option<&Node>) -> Result<Cond, ScriptError> {
    match block {
        Some(b) if items(b).next().is_some() => parse_condition(Some(b)),
        _ => Ok(Cond::False),
    }
}

pub fn parse_condition(block: Option<&Node>) -> Result<Cond, ScriptError> {
    match block.and_then(|b| items(b).next()) {
        Some(c) => parse_cond_item(c),
        None => Ok(Cond::True),
    }
}

fn parse_cmd(n: &Node) -> Result<Cmd, ScriptError> {
    let name = n.name.to_ascii_lowercase();
    let num = || {
        n.value(0).and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
    };
    let body = |skip: &[&str]| -> Result<Vec<Cmd>, ScriptError> {
        items(n)
            .filter(|c| !skip.iter().any(|k| c.name.eq_ignore_ascii_case(k)))
            .map(parse_cmd)
            .collect()
    };
    Ok(match name.as_str() {
        "delay" => Cmd::Delay(num().ok_or_else(|| err(n, "delay without a time"))?),
        "delay_days" => Cmd::DelayDays(num().ok_or_else(|| err(n, "delay_days without a count"))?),
        "if" => Cmd::If {
            cond: parse_condition(n.child("condition"))?,
            body: body(&["condition"])?,
        },
        "while" => Cmd::While {
            cond: parse_condition(n.child("condition"))?,
            body: body(&["condition"])?,
        },
        "entity.for_each" => Cmd::ForEach {
            selector: n
                .child("selector")
                .cloned()
                .ok_or_else(|| err(n, "entity.for_each without a selector"))?,
            body: body(&["selector"])?,
        },
        "rnd_command" => Cmd::Rnd(body(&[])?),
        "con" => Cmd::Con(n.value(0).and_then(Value::as_str).unwrap_or("").to_owned()),
        _ => {
            if !n.quoted_name {
                return Err(err(n, format!("unexpected command {:?}", n.name)));
            }
            Cmd::Action(Action {
                name,
                props: Props::parse(n.child("properties")),
                args: n.values().cloned().collect(),
            })
        }
    })
}

/// A command list (`{actions ...}`, `{victory_reaction ...}`).
pub fn parse_commands(block: Option<&Node>) -> Result<Vec<Cmd>, ScriptError> {
    match block {
        Some(b) => items(b).map(parse_cmd).collect(),
        None => Ok(Vec::new()),
    }
}

fn parse_trigger(n: &Node) -> Result<Trigger, ScriptError> {
    Ok(Trigger {
        name: item_name(n),
        disabled: commented(n) || n.child("disabled").is_some(),
        autoreset: n.child("autoreset").is_some(),
        cond: parse_condition(n.child("condition"))?,
        actions: parse_commands(n.child("actions"))?,
    })
}

fn text(n: &Node, key: &str) -> String {
    n.child(key)
        .and_then(|c| c.value(0))
        .map(|v| match v {
            Value::Str(s) | Value::Word(s) => s.clone(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
        })
        .unwrap_or_default()
}

fn parse_quest(n: &Node) -> Result<Quest, ScriptError> {
    let state = match n
        .child("state")
        .and_then(|c| c.value(0))
        .and_then(Value::as_str)
    {
        Some(s) => {
            QuestState::parse(s).ok_or_else(|| err(n, format!("unknown quest state {s:?}")))?
        }
        None => QuestState::Active,
    };
    let data = match n.child("quest_data") {
        Some(d) => QuestData {
            title: text(d, "name"),
            description: text(d, "description"),
            main: text(d, "quest_type").eq_ignore_ascii_case("main"),
            kingdom: text(d, "kingdom"),
            counter_text: text(d, "counter_text"),
            counter_type: text(d, "counter_type").to_ascii_lowercase(),
            tag: text(d, "tag"),
            raws: d.child("raw").map(|c| c.values().filter_map(|v| match v {
                Value::Str(s) | Value::Word(s) => Some(s.clone()),
                _ => None,
            }).collect()).unwrap_or_default(),
            count: d
                .child("count")
                .and_then(|c| c.value(0))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        },
        None => QuestData::default(),
    };
    Ok(Quest {
        name: item_name(n),
        disabled: commented(n) || n.child("disabled").is_some(),
        state,
        // The quest's three conditions are one class (SC_Quest ctor 0x669200
        // makes each with the factory at DAT_00ad0388 = 0x666f40: object
        // 0x18, ctor 0x6667b0, vt 0x8afaec). Its test (slot 5, 0x666a90)
        // starts from false and evaluates the terms only when slot 9
        // (0x6664f0, "no terms") is false [O, REA procedure_assembly]: an
        // absent or empty condition is false. So a quest without a victory
        // condition never wins and its defeat condition keeps being checked
        // (single_06's donot_destroy_castle, 22_attack's, 11_tutorial's
        // player_castle), and one without a launch condition never launches
        // by itself.
        launch: quest_condition(n.child("launch_condition"))?,
        victory: quest_condition(n.child("victory_condition"))?,
        defeat: quest_condition(n.child("defeat_condition"))?,
        on_victory: parse_commands(n.child("victory_reaction"))?,
        on_defeat: parse_commands(n.child("defeat_reaction"))?,
        data,
    })
}

impl MissionScript {
    /// From the `helper/triggers` and `helper/quests` nodes of a mission.
    pub fn parse(
        triggers: Option<&Node>,
        quests: Option<&Node>,
    ) -> Result<MissionScript, ScriptError> {
        let mut s = MissionScript::default();
        NEXT_TERM.with(|c| c.set(0));
        if let Some(t) = triggers {
            for n in t.children() {
                s.triggers.push(parse_trigger(n)?);
            }
        }
        if let Some(q) = quests {
            for n in q.children() {
                s.quests.push(parse_quest(n)?);
            }
        }
        Ok(s)
    }

    /// From a parsed mission document (`NAME.mi`).
    pub fn from_document(doc: &m2_sdl::Document) -> Result<MissionScript, ScriptError> {
        let find = |name: &str| doc.nodes().find(|n| n.name.eq_ignore_ascii_case(name));
        MissionScript::parse(find("helper/triggers"), find("helper/quests"))
    }

    pub fn trigger(&self, name: &str) -> Option<usize> {
        self.triggers
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name.trim()))
    }

    pub fn quest(&self, name: &str) -> Option<usize> {
        self.quests
            .iter()
            .position(|q| q.name.eq_ignore_ascii_case(name.trim()))
    }
}

/// `Operation` of the comparing terms (`==`, `!=`, `<<`, `<<=`, `>>`, `>=`, `>>=`).
pub fn compare(op: &str, a: f64, b: f64) -> bool {
    match op.trim() {
        "==" | "=" => a == b,
        "!=" => a != b,
        "<<" | "<" => a < b,
        "<<=" | "<=" => a <= b,
        ">>" | ">" => a > b,
        ">=" | ">>=" => a >= b,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
