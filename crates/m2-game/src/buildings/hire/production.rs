//! After an order is accepted: ProductionManager queues (scene ext vt 0x89cc04, ctor 0x57f180),
//! EntitySeller trade-order lists (vt 0x89d8cc), hire completion (RecruitHeroOrderCallback
//! 0x5862a0) and spawn placement (0x421ac0, the only synced RNG draws in this module).

use std::collections::{BTreeMap, VecDeque};

use m2_sim::num::{st, Lcg};

use super::{EntityId, Event};

/// |production time| at or below this finishes an order at once (TradeOrder update 0x44b000, f32 at 0x886360) [O].
pub const INSTANT_TIME: f32 = 1e-5;

/// One TradeOrder progress step (0x44b000) [O]: progress += dt / time, rounded to f32; a time with
/// |time| <= 1e-5 sets progress to 1. NaN time takes the division path. `time` is commodity vt[5]
/// (0x58c610: "Production time" at Commodity+0xa4, default 0; inventions: DB time at +0x258).
pub fn trade_progress_step(progress: f32, dt: f32, time: f32) -> f32 {
    if !(time.abs() <= INSTANT_TIME) {
        st(dt as f64 / time as f64 + progress as f64)
    } else {
        1.0
    }
}

/// A production time the UI treats as instant (0x57c610: |T| < 1e-5) [O].
pub fn is_instant(time: f32) -> bool {
    time.abs() < INSTANT_TIME
}

/// Order lists per EntitySeller, one per commodity type (lists at +0x24 + 0xc*i, quant 0x589810) [O].
pub const SELLER_LISTS: usize = 15;

/// Commodity type (list index) of hired units (PM wrapper 0x57eec0) [O].
pub const CTYPE_UNIT: usize = 0;
/// Commodity type of inventions (PM wrapper 0x57eee0) [O].
pub const CTYPE_INVENTION: usize = 3;
/// Commodity type of temporary actions (PM wrapper 0x57f030) [O].
pub const CTYPE_TEMPORARY_ACTION: usize = 4;

/// A TradeOrder in a seller list (vt 0x886378): name +0x24, type +0x40, progress +0x1c [O].
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct TradeOrder {
    /// Commodity name the order is for (+0x24).
    pub name: String,
    /// Commodity type = list index (+0x40).
    pub ctype: usize,
    /// Progress 0..1 (+0x1c).
    pub progress: f32,
    /// Production time in seconds (commodity vt[5]).
    pub time: f32,
}

/// Commodity calls made while orders move through a seller list; `economy` implements them.
pub trait CommodityHooks {
    /// Order vt[5] 0x44b0a0 → commodity vt[17](purse, seller): on placement and again on becoming front [O].
    fn on_placed(&mut self, order: &TradeOrder);
    /// Order vt[6] 0x44aeb0 → commodity vt[16](purse, seller): order became the list front (inventions start research, 0x444d40) [O].
    fn on_front(&mut self, order: &TradeOrder);
    /// TradeOrderWithCallback 0x5890b0 → callback vt[5]: progress reached 1 (hire 0x5862a0, invention no-op 0x580230) [O].
    fn on_complete(&mut self, order: &TradeOrder);
}

/// One EntitySeller's 15 order lists (vt 0x89d8cc, OnNotify 0x58a370) [O].
#[derive(Clone, Debug)]
pub struct SellerOrders {
    /// The seller entity (event payloads).
    pub owner: EntityId,
    /// The lists, indexed by commodity type.
    pub lists: Vec<VecDeque<TradeOrder>>,
}

impl SellerOrders {
    /// Empty lists for a seller (EntitySeller ctor) [I].
    pub fn new(owner: EntityId) -> Self {
        SellerOrders { owner, lists: vec![VecDeque::new(); SELLER_LISTS] }
    }

    /// PlaceOrder 0x57d390 → 0x589400 [O]: push back, vt[5]; if it is now alone, vt[6]; then 0x6ad180.
    pub fn place(&mut self, order: TradeOrder, hooks: &mut impl CommodityHooks, events: &mut Vec<Event>) {
        let ctype = order.ctype;
        let name = order.name.clone();
        let list = &mut self.lists[ctype];
        list.push_back(order);
        hooks.on_placed(list.back().unwrap());
        if list.len() == 1 {
            hooks.on_front(list.front().unwrap());
        }
        events.push(Event::OrderPlaced { seller: self.owner, ctype, name });
    }

    /// Whether the seller still holds an order of this type and name (0x589520) [O].
    pub fn holds(&self, ctype: usize, name: &str) -> bool {
        self.lists[ctype].iter().any(|o| o.name == name)
    }

    /// Cancel 0x58a710 [O]: removes the first matching order; the caller then calls commodity vt[15]
    /// (0x44ae90, population release for units) and the economy refund (0x4b17a0/0x4b1380).
    /// [U] whether a new front gets vt[5]/vt[6] here was not traced.
    pub fn cancel(&mut self, ctype: usize, name: &str) -> Option<TradeOrder> {
        let i = self.lists[ctype].iter().position(|o| o.name == name)?;
        self.lists[ctype].remove(i)
    }

    /// Seller quant (NC 9 → 0x589810) [O]. `owner_alive` is false when the owner has Health with value
    /// <= 0 (0x589910): then nothing moves. Per list in index order: the front steps; at progress >= 1
    /// the callback fires, 0x6ad182 is sent, the order is dropped and the new front gets vt[5] then
    /// vt[6]; it first progresses on the next quant.
    pub fn quant(&mut self, dt: f32, owner_alive: bool, hooks: &mut impl CommodityHooks, events: &mut Vec<Event>) {
        if !owner_alive {
            return;
        }
        for ctype in 0..SELLER_LISTS {
            let list = &mut self.lists[ctype];
            let Some(front) = list.front_mut() else { continue };
            front.progress = trade_progress_step(front.progress, dt, front.time);
            if front.progress >= 1.0 {
                hooks.on_complete(front);
                events.push(Event::OrderFinished { seller: self.owner, ctype, name: front.name.clone() });
                list.pop_front();
                if let Some(next) = list.front() {
                    hooks.on_placed(next);
                    hooks.on_front(next);
                }
            }
        }
    }
}

/// Kind of a ProductionOrderRequest (+0xc) [O wrappers 0x57eec0 / 0x57eee0 / 0x57f030].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// Hire a unit (RecruitHeroUserAction 0x636560).
    Recruit,
    /// Research (InventUserAction 0x635000).
    Invent,
    /// Temporary action (BuyTmpActionUserAction 0x6366c0).
    TemporaryAction,
}

impl RequestKind {
    /// Commodity type (seller list) the request's trade order goes to [O].
    pub fn ctype(self) -> usize {
        match self {
            RequestKind::Recruit => CTYPE_UNIT,
            RequestKind::Invent => CTYPE_INVENTION,
            RequestKind::TemporaryAction => CTYPE_TEMPORARY_ACTION,
        }
    }
}

/// A ProductionOrderRequest (0x5c bytes, ctor 0x57cdf0, which places the trade order at once) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct ProductionRequest {
    /// +0xc.
    pub kind: RequestKind,
    /// +0x10, set by 0x57bba0 when the request is the queue front.
    pub started: bool,
    /// +0x14 ([U] how the exe assigns it).
    pub uid: u32,
    /// Seller entity id, u16 (+0x30).
    pub seller: u16,
    /// Purse (+0x38).
    pub purse: u32,
    /// Commodity id tag (+0x3c).
    pub commodity: String,
    /// Trade order name (+0x40).
    pub order_name: String,
}

/// Seller-side facts the PM reads to decide whether a request is done (0x57bd50).
pub trait SellerStatus {
    /// Seller entity exists and has its EntitySeller ext (index 0x44a060).
    fn seller_exists(&self, seller: u16) -> bool;
    /// Seller list `ctype` still holds the order (0x589520).
    fn seller_holds(&self, seller: u16, ctype: usize, order_name: &str) -> bool;
    /// The seller's temporary_action_holder still has a record (0x565610).
    fn holder_busy(&self, seller: u16) -> bool;
}

/// IsDone 0x57bd50 [O]: done if the seller is gone, else not while the seller holds the order, and
/// for temporary actions not while the holder still runs.
pub fn request_done(req: &ProductionRequest, s: &impl SellerStatus) -> bool {
    if !s.seller_exists(req.seller) {
        return true;
    }
    if s.seller_holds(req.seller, req.kind.ctype(), &req.order_name) {
        return false;
    }
    !(req.kind == RequestKind::TemporaryAction && s.holder_busy(req.seller))
}

/// Progress in percent shown for a request (0x57bdf0) [O]; `order` is the trade order progress if the
/// seller still holds it, `holder` the (elapsed, life) of the action record for temporary actions.
/// [I] 0 when neither applies and the request has not started.
pub fn progress_percent(req: &ProductionRequest, order: Option<f32>, holder: Option<(f32, f32)>) -> f32 {
    if req.kind == RequestKind::TemporaryAction {
        if let Some((elapsed, life)) = holder {
            return st(elapsed as f64 / life as f64 * 100.0);
        }
    }
    match order {
        Some(p) => st(p as f64 * 100.0),
        None if req.started => 100.0,
        None => 0.0,
    }
}

/// Queue length limit per seller (PM byte +0x1c, set to 4 in ctor 0x57f180) [O].
pub const MAX_QUEUE: usize = 4;

/// The ProductionManager: queues keyed by (kingdom 0x40fdf0(seller), seller id) [O]. [I] the std::map
/// order is kingdom then seller ascending, as BTreeMap iterates.
#[derive(Clone, Debug)]
pub struct ProductionManager {
    /// Per-seller limit.
    pub max_queue: usize,
    /// Queues of requests.
    pub queues: BTreeMap<(u32, u16), VecDeque<ProductionRequest>>,
}

impl Default for ProductionManager {
    fn default() -> Self {
        ProductionManager { max_queue: MAX_QUEUE, queues: BTreeMap::new() }
    }
}

impl ProductionManager {
    /// CanOrder 0x57e370 [O]: queue not full, no duplicate invention request (0x57db60: purse, seller,
    /// type, id) and the seller check 0x58a9f0 (`seller_ok`, economy).
    pub fn can_order(&self, kingdom: u32, req: &ProductionRequest, seller_ok: bool) -> bool {
        let q = self.queues.get(&(kingdom, req.seller));
        if q.map_or(0, |q| q.len()) >= self.max_queue {
            return false;
        }
        let dup = req.kind == RequestKind::Invent
            && q.is_some_and(|q| {
                q.iter().any(|r| r.purse == req.purse && r.kind == req.kind && r.commodity == req.commodity)
            });
        !dup && seller_ok
    }

    /// Create 0x57edd0 + enqueue 0x57e9c0 [O]. The caller has already placed the trade order (request
    /// ctor 0x57cdf0). Returns false when the queue is full: the request is dropped but its trade
    /// order stays placed ([I] orphan order that still completes).
    pub fn create(&mut self, kingdom: u32, req: ProductionRequest, events: &mut Vec<Event>) -> bool {
        let seller = req.seller;
        let q = self.queues.entry((kingdom, seller)).or_default();
        if q.len() >= self.max_queue {
            return false;
        }
        q.push_back(req);
        events.push(Event::RequestQueued { kingdom, seller });
        true
    }

    /// PM quant 0x57df70 [O]: per queue, mark the front started (0x57bba0); if it is done, drop it,
    /// send 0x6ad184 and start the next front. At most one completion per queue per quant.
    pub fn quant(&mut self, status: &impl SellerStatus, events: &mut Vec<Event>) {
        for (&(kingdom, seller), q) in self.queues.iter_mut() {
            let Some(front) = q.front_mut() else { continue };
            front.started = true;
            if request_done(front, status) {
                let uid = front.uid;
                q.pop_front();
                events.push(Event::RequestDone { kingdom, uid, seller });
                if let Some(next) = q.front_mut() {
                    next.started = true;
                }
            }
        }
    }

    /// Cancel 0x57e5f0(uid) [O]: `cancel_order` does the seller cancel (0x57ddb0 → 0x57c5b0 →
    /// 0x58a710), then the request is erased (0x57ff40) and 0x6ad185 sent.
    pub fn cancel(&mut self, uid: u32, mut cancel_order: impl FnMut(&ProductionRequest), events: &mut Vec<Event>) -> bool {
        for (&(kingdom, seller), q) in self.queues.iter_mut() {
            if let Some(i) = q.iter().position(|r| r.uid == uid) {
                cancel_order(&q[i]);
                q.remove(i);
                events.push(Event::RequestCancelled { kingdom, uid, seller });
                return true;
            }
        }
        false
    }
}

/// Squared distance at or below which the spawn point is the origin (f32 at 0x9b0c88) [O].
pub const PLACE_MIN_DIST2: f32 = 1e-10;
/// Distance at or below which the facing is random (f32 at 0x881a90) [O].
pub const PLACE_MIN_DIST: f32 = 0.01;
/// Push-out step size when the mover has no size (0x4213d0, f32 at 0x882e2c) [O].
pub const PLACE_DEFAULT_STEP: f32 = 0.0001;
/// Push-out iteration limit passed to 0x421a40 [O].
pub const PUSH_OUT_STEPS: u32 = 20;

fn centered(raw: u32) -> f32 {
    st((raw >> 8) as f64 * (1.0 / 16_777_216.0) - 0.5)
}

/// Facing of a placed entity (0x421ac0) [O]: the unit vector from `origin` to `pos` in the xy plane;
/// if they are within 0.01 (or 1e-10 squared, or NaN) two synced draws are made inline
/// (0x421b93..0x421bcb): x from the SECOND draw, y from the FIRST, each (raw>>8)/2^24 - 0.5; not
/// normalised; z = 0 on both random paths (x87 leftover is the fldz 0) [O asm re-read].
pub fn spawn_direction(pos: [f32; 3], origin: [f32; 3], rng: &mut Lcg) -> [f32; 3] {
    let dx = pos[0] as f64 - origin[0] as f64;
    let dy = pos[1] as f64 - origin[1] as f64;
    let d2 = dy * dy + dx * dx;
    if d2 > PLACE_MIN_DIST2 as f64 {
        let len = d2.sqrt();
        if len > PLACE_MIN_DIST as f64 {
            let inv = 1.0 / len;
            return [st(dx * inv), st(dy * inv), 0.0];
        }
    }
    let first = rng.next_raw();
    let second = rng.next_raw();
    [centered(second), centered(first), 0.0]
}

/// Push-out 0x421a40(mover, n) [O]: while the mover at `p` is occupied (0x421570), up to n+1 steps,
/// move by `step` (doubled from the 11th step on), each component rounded to f32.
pub fn push_out(mut p: [f32; 3], step: [f32; 3], n: u32, occupied: impl Fn([f32; 3]) -> bool) -> [f32; 3] {
    let mut i = 0;
    while i <= n && occupied(p) {
        let k = if i < 10 { 1.0 } else { 2.0 };
        for c in 0..3 {
            p[c] = st(p[c] as f64 + step[c] as f64 * k);
        }
        i += 1;
    }
    p
}

/// Arguments the placement passes to SetPlacement (position pushed out, facing unscaled) [O].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Final position.
    pub pos: [f32; 3],
    /// Facing (not scaled).
    pub dir: [f32; 3],
}

/// Placement 0x421ac0(entity, pos, origin) [O]. `mover`: None when the entity has no mover ext
/// (index 0x41fdc0): no draws, no placement. Some(size) is 0x4213d0 (mover+0x1c → f32 +4), None
/// inside means the 0.0001 default. Step = dir * size per component.
pub fn place(
    pos: [f32; 3],
    origin: [f32; 3],
    mover: Option<Option<f32>>,
    rng: &mut Lcg,
    occupied: impl Fn([f32; 3]) -> bool,
) -> Option<Placement> {
    let size = mover?.unwrap_or(PLACE_DEFAULT_STEP);
    let dir = spawn_direction(pos, origin, rng);
    let step = [st(dir[0] as f64 * size as f64), st(dir[1] as f64 * size as f64), st(dir[2] as f64 * size as f64)];
    Some(Placement { pos: push_out(pos, step, PUSH_OUT_STEPS, occupied), dir })
}

/// Engine services a hire completion needs (owners: buildings, behaviour, scene).
pub trait HireEngine {
    /// "door_p" bone of the seller's current model (0x5441b0, model by Upgrades+0x208); None without it.
    fn door_point(&self, seller: EntityId) -> Option<[f32; 3]>;
    /// Entity position (+0x54).
    fn position(&self, e: EntityId) -> [f32; 3];
    /// eSpawn(unit type).Manager(0) at the spawn point; None on failure ([U] exe handling).
    fn spawn(&mut self, unit_type: &str, at: [f32; 3]) -> Option<EntityId>;
    /// Mover size as [`place`] takes it.
    fn mover_size(&self, unit: EntityId) -> Option<Option<f32>>;
    /// 0x421570: the unit's mover at `p` overlaps something ([U] exact test).
    fn occupied(&self, unit: EntityId, p: [f32; 3]) -> bool;
    /// SetPlacement(entity, pos, dir).
    fn set_placement(&mut self, unit: EntityId, pos: [f32; 3], dir: [f32; 3]);
    /// Copy the kingdom (0x65c980) when the seller's nationality has a fatherland (+0x2c).
    fn copy_kingdom_if_fatherland(&mut self, seller: EntityId, unit: EntityId);
    /// For population-counted units (CommodityUnit+0x13c): reserved-- (0x418ce0) then add (0x418c60).
    fn population_hired(&mut self, seller: EntityId, unit: EntityId);
    /// SetOwnerBuilding 0x716fc0 (Building guild, else GuildExtender guild).
    fn set_owner_building(&mut self, unit: EntityId, building: EntityId);
    /// UI/voice notice, local player only (0x7b2950 / 0x7b2a20).
    fn notify_hired(&mut self, seller: EntityId, unit: EntityId);
}

/// RecruitHeroOrderCallback::OnComplete 0x5862a0 [O], in the exe's order. Spawn point = door bone or
/// the seller position; without a door bone the placement makes 2 synced draws. No level is set.
pub fn complete_hire(
    engine: &mut impl HireEngine,
    rng: &mut Lcg,
    seller: EntityId,
    unit_type: &str,
    counts_population: bool,
) -> Option<EntityId> {
    let origin = engine.position(seller);
    let door = engine.door_point(seller).unwrap_or(origin);
    let unit = engine.spawn(unit_type, door)?;
    let mover = engine.mover_size(unit);
    let placed = place(door, origin, mover, rng, |p| engine.occupied(unit, p));
    if let Some(pl) = placed {
        engine.set_placement(unit, pl.pos, pl.dir);
    }
    engine.copy_kingdom_if_fatherland(seller, unit);
    if counts_population {
        engine.population_hired(seller, unit);
    }
    engine.set_owner_building(unit, seller);
    engine.notify_hired(seller, unit);
    Some(unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Hooks(Vec<String>);
    impl CommodityHooks for Hooks {
        fn on_placed(&mut self, o: &TradeOrder) {
            self.0.push(format!("placed {}", o.name));
        }
        fn on_front(&mut self, o: &TradeOrder) {
            self.0.push(format!("front {}", o.name));
        }
        fn on_complete(&mut self, o: &TradeOrder) {
            self.0.push(format!("done {}", o.name));
        }
    }

    #[test]
    fn progress_steps() {
        assert_eq!(trade_progress_step(0.5, 0.5, 1.0), 1.0);
        assert_eq!(trade_progress_step(0.0, 0.1, 10.0), 0.01f32);
        assert_eq!(trade_progress_step(0.3, 0.1, 0.0), 1.0);
        assert_eq!(trade_progress_step(0.3, 0.1, 1e-6), 1.0);
        assert!(trade_progress_step(0.0, 0.1, f32::NAN).is_nan());
        assert!(is_instant(0.0) && !is_instant(10.0));
    }

    #[test]
    fn seller_list_moves_one_order_per_quant() {
        let mut s = SellerOrders::new(EntityId(7));
        let mut h = Hooks(vec![]);
        let mut ev = vec![];
        for n in ["a", "b"] {
            s.place(TradeOrder { name: n.into(), ctype: 0, progress: 0.0, time: 1.0 }, &mut h, &mut ev);
        }
        assert_eq!(h.0, ["placed a", "front a", "placed b"]);
        s.quant(0.5, true, &mut h, &mut ev);
        s.quant(0.5, false, &mut h, &mut ev); // dead owner: frozen
        assert_eq!(s.lists[0][0].progress, 0.5);
        s.quant(0.5, true, &mut h, &mut ev);
        assert_eq!(&h.0[3..], ["done a", "placed b", "front b"]);
        assert_eq!(s.lists[0][0].progress, 0.0); // b starts next quant
        assert_eq!(ev.last().unwrap().id(), 0x6ad182);
        assert!(s.holds(0, "b") && !s.holds(0, "a"));
    }

    struct St(bool);
    impl SellerStatus for St {
        fn seller_exists(&self, _: u16) -> bool {
            true
        }
        fn seller_holds(&self, _: u16, _: usize, _: &str) -> bool {
            self.0
        }
        fn holder_busy(&self, _: u16) -> bool {
            false
        }
    }

    fn req(uid: u32) -> ProductionRequest {
        ProductionRequest {
            kind: RequestKind::Invent,
            started: false,
            uid,
            seller: 3,
            purse: 1,
            commodity: format!("c{uid}"),
            order_name: format!("o{uid}"),
        }
    }

    #[test]
    fn manager_queue_limit_and_completion() {
        let mut pm = ProductionManager::default();
        let mut ev = vec![];
        for uid in 0..4 {
            assert!(pm.can_order(1, &req(uid), true));
            assert!(pm.create(1, req(uid), &mut ev));
        }
        assert!(!pm.can_order(1, &req(9), true));
        assert!(!pm.create(1, req(9), &mut ev));
        let mut dup = req(10);
        dup.commodity = "c2".into();
        let mut pm2 = ProductionManager::default();
        pm2.create(1, req(2), &mut ev);
        assert!(!pm2.can_order(1, &dup, true));
        pm.quant(&St(true), &mut ev);
        assert_eq!(pm.queues[&(1, 3)].len(), 4);
        pm.quant(&St(false), &mut ev);
        pm.quant(&St(false), &mut ev);
        assert_eq!(pm.queues[&(1, 3)].len(), 2);
        assert_eq!(ev.last(), Some(&Event::RequestDone { kingdom: 1, uid: 1, seller: 3 }));
        assert!(pm.cancel(3, |_| {}, &mut ev));
        assert_eq!(pm.queues[&(1, 3)].len(), 1);
    }

    #[test]
    fn placement_draws_only_near_origin() {
        let mut rng = Lcg::new(0);
        let d = spawn_direction([3.0, 4.0, 0.0], [0.0, 0.0, 0.0], &mut rng);
        assert_eq!(d, [0.6, 0.8, 0.0]);
        assert_eq!(rng.counter, 0);
        let d = spawn_direction([1.0, 1.0, 0.0], [1.0, 1.005, 0.0], &mut rng);
        assert_eq!(rng.counter, 2);
        let s1 = 0x2AA0_1D31u32;
        let s2 = s1.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
        assert_eq!(d[1], ((s1 >> 8) as f64 / 16_777_216.0 - 0.5) as f32);
        assert!((d[1] + 0.333_494_4).abs() < 1e-6);
        assert_eq!(d[0], ((s2 >> 8) as f64 / 16_777_216.0 - 0.5) as f32);
    }

    #[test]
    fn push_out_doubles_after_ten_steps() {
        let p = push_out([0.0; 3], [0.25, 0.0, 0.0], 20, |p| p[0] < 3.0);
        assert_eq!(p[0], 3.0);
        let p = push_out([0.0; 3], [0.25, 0.0, 0.0], 20, |_| true);
        assert_eq!(p[0], 8.0); // 10 * 0.25 + 11 * 0.5
        let mut rng = Lcg::new(5);
        assert!(place([0.0; 3], [0.0; 3], None, &mut rng, |_| true).is_none());
        assert_eq!(rng.counter, 0);
    }
}
