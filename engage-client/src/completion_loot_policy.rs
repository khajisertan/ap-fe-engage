//! Fault selection only. Production owns all state changes and recovery latches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Normal, CompletionContext, CompletionCheck, CompletionCheckOnce, LootRecordOnce, LootStaged, LootExhausted, LootExhaustedOnce, DeliveryAfterMutation, DeliveryAckOnce, ResourceSetOnce, FundingAckOnce, ShopAckOnce }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Point { CompletionContext, CompletionCheck, LootRecord, LootFlush, LootStage, DeliveryAfterMutation, DeliveryAck, ResourceSet, FundingAck, ShopAck }
impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "resource_set_once"=>Self::ResourceSetOnce,"funding_ack_once"=>Self::FundingAckOnce,"shop_ack_once"=>Self::ShopAckOnce,
            "normal" => Self::Normal, "completion_context" => Self::CompletionContext,
            "completion_check" => Self::CompletionCheck, "completion_check_once" => Self::CompletionCheckOnce, "loot_record_once" => Self::LootRecordOnce, "loot_staged" => Self::LootStaged,
            "loot_exhausted_once"=>Self::LootExhaustedOnce, "delivery_ack_once"=>Self::DeliveryAckOnce, "loot_exhausted" => Self::LootExhausted, "delivery_after_mutation" => Self::DeliveryAfterMutation,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::ResourceSetOnce=>"resource_set_once",Self::FundingAckOnce=>"funding_ack_once",Self::ShopAckOnce=>"shop_ack_once",
            Self::Normal => "normal", Self::CompletionContext => "completion_context",
            Self::CompletionCheck => "completion_check", Self::CompletionCheckOnce => "completion_check_once", Self::LootRecordOnce => "loot_record_once", Self::LootStaged => "loot_staged",
            Self::LootExhaustedOnce=>"loot_exhausted_once", Self::DeliveryAckOnce=>"delivery_ack_once", Self::LootExhausted => "loot_exhausted", Self::DeliveryAfterMutation => "delivery_after_mutation",
        }
    }
    pub fn rejects(self, point: Point, consumed: bool) -> bool {
        matches!((self, point),
            (Self::CompletionContext, Point::CompletionContext) |
            (Self::CompletionCheck, Point::CompletionCheck) |
            (Self::LootStaged, Point::LootRecord | Point::LootFlush) |
            (Self::LootExhausted, Point::LootRecord | Point::LootFlush | Point::LootStage))
            || (self==Self::LootExhaustedOnce&&matches!(point,Point::LootRecord|Point::LootStage)&&!consumed)
            || (matches!((self,point),(Self::ResourceSetOnce,Point::ResourceSet)|(Self::FundingAckOnce,Point::FundingAck)|(Self::ShopAckOnce,Point::ShopAck))&&!consumed)
            || (self==Self::DeliveryAckOnce&&point==Point::DeliveryAck&&!consumed)
            || (self==Self::LootRecordOnce&&point==Point::LootRecord&&!consumed)
            || (self==Self::CompletionCheckOnce&&point==Point::CompletionCheck&&!consumed)
            || (self == Self::DeliveryAfterMutation && point == Point::DeliveryAfterMutation && !consumed)
    }
}
pub fn in_scope(expected: &str, actual: &str, mission: u8, point: Point) -> bool {
    !expected.is_empty() && expected == actual
        && (mission == 4 || matches!(point,Point::DeliveryAfterMutation|Point::DeliveryAck|Point::ResourceSet|Point::FundingAck|Point::ShopAck))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_faults_are_one_shot_and_only_at_the_selected_boundary(){
        for (mode,point) in [(Mode::DeliveryAckOnce,Point::DeliveryAck),(Mode::ResourceSetOnce,Point::ResourceSet),(Mode::FundingAckOnce,Point::FundingAck),(Mode::ShopAckOnce,Point::ShopAck)]{
            assert_eq!(Mode::parse(mode.name()),Some(mode));
            assert!(mode.rejects(point,false));assert!(!mode.rejects(point,true));
            assert!(!mode.rejects(Point::DeliveryAfterMutation,false));
            assert!(in_scope("run","run",0,point));assert!(!in_scope("run","foreign",0,point));
        }
        assert!(Mode::LootExhaustedOnce.rejects(Point::LootRecord,false));
        assert!(Mode::LootExhaustedOnce.rejects(Point::LootStage,false));
        assert!(!Mode::LootExhaustedOnce.rejects(Point::LootRecord,true));
        assert!(!Mode::LootExhaustedOnce.rejects(Point::LootStage,true));
    }
    #[test]
    fn faults_preserve_the_native_boundary_order() {
        for mode in [Mode::CompletionContext, Mode::CompletionCheck] {
            assert!(mode.rejects(if mode == Mode::CompletionContext { Point::CompletionContext } else { Point::CompletionCheck }, false));
            assert!(!mode.rejects(Point::LootStage, false));
            assert!(!mode.rejects(Point::DeliveryAfterMutation, false));
        }
        assert!(Mode::LootStaged.rejects(Point::LootRecord, false));
        assert!(Mode::LootStaged.rejects(Point::LootFlush, false));
        assert!(!Mode::LootStaged.rejects(Point::LootStage, false));
        assert!(Mode::LootExhausted.rejects(Point::LootStage, false));
        assert!(Mode::DeliveryAfterMutation.rejects(Point::DeliveryAfterMutation, false));
        assert!(!Mode::DeliveryAfterMutation.rejects(Point::DeliveryAfterMutation, true));
        for point in [Point::CompletionContext, Point::CompletionCheck, Point::LootRecord, Point::LootFlush, Point::LootStage, Point::DeliveryAfterMutation] {
            assert!(!Mode::Normal.rejects(point, false));
        }
    }
    #[test]
    fn foreign_save_or_route_never_receives_a_fault() {
        assert!(!in_scope("", "", 4, Point::LootRecord));
        assert!(!in_scope("fixture", "foreign", 4, Point::LootRecord));
        assert!(!in_scope("fixture", "fixture", 5, Point::LootRecord));
        assert!(in_scope("fixture", "fixture", 4, Point::LootRecord));
        assert!(in_scope("fixture", "fixture", 0, Point::DeliveryAfterMutation));
        assert_eq!(Mode::parse("erase_history"), None);
    }
}
