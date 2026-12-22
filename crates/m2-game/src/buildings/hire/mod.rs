//! `hire`: everything after a shop order is accepted (ProductionManager queue, EntitySeller trade
//! orders, hire completion and spawn placement), guild unit lists, Home residents, KeepPopulation,
//! PopulationManager, DelayedUnitUpgrade, TemporaryActionHolder and research (Laboratory/Inventions).
//!
//! Addresses are Majesty2.exe (MSVC8 x86) virtual addresses. Tags: [O] seen in asm/decompile,
//! [I] inferred, [U] not traced. Purchase, price and gold belong to `economy`; unit AI to
//! `behaviour`; walking into buildings to `tasks`: those reach this module through small traits.
//! `dt` everywhere is the quant length in seconds as the f32 the engine passes to NC 9 handlers.

pub mod data;
pub mod production;
pub mod research;
pub mod residents;
pub mod upgrade;

/// An entity handle (the exe passes Entity pointers; any stable id works) [I].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(pub u32);

/// Event, notify and notification-class ids used by this module (all [O] at the cited sites).
pub mod ids {
    /// Event: order placed in a seller list (EntitySeller PlaceOrder 0x589400).
    pub const EV_ORDER_PLACED: u32 = 0x6ad180;
    /// Event: seller order finished {seller owner, commodity id, order vt[7]} (seller quant 0x589810).
    pub const EV_ORDER_FINISHED: u32 = 0x6ad182;
    /// Event: production request queued {queue, seller} (ProductionManager create 0x57edd0).
    pub const EV_REQUEST_QUEUED: u32 = 0x6ad183;
    /// Event: front production request done {queue, uid, seller} (PM quant 0x57df70).
    pub const EV_REQUEST_DONE: u32 = 0x6ad184;
    /// Event: production request cancelled (PM cancel 0x57e5f0).
    pub const EV_REQUEST_CANCELLED: u32 = 0x6ad185;
    /// Event: building gained population points (sent by 0x544420, PopulationManager 0x4188b0).
    pub const EV_BUILDING_POPULATION: u32 = 0x6ad110;
    /// Event: building changed kingdom {building, old, new} (PopulationManager 0x4188b0).
    pub const EV_BUILDING_KINGDOM: u32 = 0x6ad0c3;
    /// Event: a unit entered a Home owned by a Building (Home::Enter 0x56c2f0).
    pub const EV_HOME_ENTERED: u32 = 0x6ad112;
    /// Event: a unit left a Home owned by a Building (Home::Leave 0x56ba80).
    pub const EV_HOME_LEFT: u32 = 0x6ad113;
    /// Event: a UnitsList slot was cleared {owner building, unit} (UnitsList vt[3] 0x4135c0).
    pub const EV_GUILD_UNIT_LOST: u32 = 0x6ad11c;
    /// Event: unit entered / left a building (Unit ext 0x716a60 / 0x716c90).
    pub const EV_UNIT_ENTER_BUILDING: u32 = 0x6ad132;
    /// Event: unit left a building (Unit ext 0x716c90).
    pub const EV_UNIT_LEAVE_BUILDING: u32 = 0x6ad133;
    /// Event: delayed unit upgrade swapped units {old, new} (0x564720).
    pub const EV_UNIT_UPGRADED: u32 = 0x6ad13c;
    /// Event: invention finished {name, Building, kingdom} (Laboratory quant 0x642b50, global 0x645750).
    pub const EV_INVENTED: u32 = 0x6ad168;
    /// Event: entity deleted, handled by EntitySmartVector 0x413480.
    pub const EV_ENTITY_DELETED: u32 = 0x32e7;
    /// Notify to a building owner: unit added to its guild (Building guild AddUnit 0x5479b0).
    pub const NOTIFY_GUILD_UNIT_ADDED: u32 = 0x5f;
    /// Notify to the owner building: unit leaves the guild (sent by Unit ext on NC 0x32; Building 0x54b080).
    pub const NOTIFY_GUILD_UNIT_LEFT: u32 = 0x60;
    /// Notify to a spawner owner: an entity was spawned (EntitySpawner 0x68e370; KeepPopulation 0x53e780).
    pub const NOTIFY_SPAWNED: u32 = 0x4c;
    /// Notify after the upgrade level copy (0x56a820).
    pub const NOTIFY_LEVEL_SET: u32 = 0x35;
    /// Notification class: spawn (KeepPopulation subscribes on it).
    pub const NC_SPAWN: u32 = 7;
    /// Notification class: quant (gated by scene+0x504 for Home and EntitySpawner).
    pub const NC_QUANT: u32 = 9;
    /// Notification class: delete (KeepPopulation unsubscribes on it).
    pub const NC_DELETE: u32 = 0xc;
}

/// An outgoing event with its payload, in the order the exe sends it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// 0x6ad180 (0x589400).
    OrderPlaced { seller: EntityId, ctype: usize, name: String },
    /// 0x6ad182 (0x589810).
    OrderFinished { seller: EntityId, ctype: usize, name: String },
    /// 0x6ad183 (0x57edd0).
    RequestQueued { kingdom: u32, seller: u16 },
    /// 0x6ad184 (0x57df70).
    RequestDone { kingdom: u32, uid: u32, seller: u16 },
    /// 0x6ad185 (0x57e5f0).
    RequestCancelled { kingdom: u32, uid: u32, seller: u16 },
    /// 0x6ad11c (0x4135c0).
    GuildUnitLost { building: Option<EntityId>, unit: EntityId },
    /// 0x6ad112 (0x56c2f0).
    HomeEntered { home: EntityId, unit: EntityId },
    /// 0x6ad113 (0x56ba80).
    HomeLeft { home: EntityId, unit: EntityId },
    /// 0x6ad168 (0x642b50 / 0x645750).
    Invented { name: String, building: Option<EntityId>, kingdom: u32 },
    /// 0x6ad13c (0x564720).
    UnitUpgraded { old: EntityId, new: EntityId },
}

impl Event {
    /// The exe's event id for this event (see [`ids`]).
    pub fn id(&self) -> u32 {
        match self {
            Event::OrderPlaced { .. } => ids::EV_ORDER_PLACED,
            Event::OrderFinished { .. } => ids::EV_ORDER_FINISHED,
            Event::RequestQueued { .. } => ids::EV_REQUEST_QUEUED,
            Event::RequestDone { .. } => ids::EV_REQUEST_DONE,
            Event::RequestCancelled { .. } => ids::EV_REQUEST_CANCELLED,
            Event::GuildUnitLost { .. } => ids::EV_GUILD_UNIT_LOST,
            Event::HomeEntered { .. } => ids::EV_HOME_ENTERED,
            Event::HomeLeft { .. } => ids::EV_HOME_LEFT,
            Event::Invented { .. } => ids::EV_INVENTED,
            Event::UnitUpgraded { .. } => ids::EV_UNIT_UPGRADED,
        }
    }
}
