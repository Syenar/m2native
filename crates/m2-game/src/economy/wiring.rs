//! Glue between the parts: the reward/income code reaches unit purses through
//! `rewards::UnitCards`; `cards::Unit` is the real purse (Unit+0x44 tax card,
//! +0x48 personal card, keeper at card+0x20).

use super::cards::Unit;
use super::rewards::{Card, UnitCards};
use super::treasure::Keeper;

impl UnitCards for Unit {
    fn card(&mut self, c: Card) -> Option<&mut dyn Keeper> {
        let card = match c {
            Card::Tax => self.tax.as_mut(),
            Card::Personal => self.personal.as_mut(),
        };
        card.map(|k| &mut k.treasure as &mut dyn Keeper)
    }
}

#[cfg(test)]
mod tests {
    use super::super::cards::Unit;
    use super::super::rewards::give_money;
    use super::super::sdl;
    use super::super::treasure::Kind;

    #[test]
    fn reward_reaches_both_cards() {
        let n = &sdl::parse(br#"{"Unit" {sos 0.6} {TaxCashCard {CanGetFromCard} {SatietyBarrier 250.0} {Classes "hero_warrior"}} {PersonalCashCard {CanGetFromCard} {SatietyBarrier 250.0} {Classes "hero_warrior"}}}"#).unwrap()[0];
        let mut u = Unit::default();
        u.load(n).unwrap();
        assert!(give_money(&mut u, 75.0).unwrap());
        assert_eq!(u.tax.as_ref().unwrap().treasure.get(Kind::Money), 37.5);
        assert_eq!(u.personal.as_ref().unwrap().treasure.get(Kind::Money), 37.5);
    }
}
