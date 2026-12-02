//! Initial deterministic personal + class growth policy, applied only at joining.
use crate::catalogue::RecruitPlan;

/// Permanent receipt plans start at level 1 and add two levels per clear. Level 40 can
/// represent several clear counts, all of which already reach the SP cap.
pub fn joining_skill_points(plan: &RecruitPlan, native_start: i32) -> i32 {
    let clears = i32::from(plan.effective_level.saturating_sub(1) / 2);
    native_start.max((300 + 100 * clears).min(2_000))
}

/// Authorize replacing only the authored inventory on a freshly joined actor.
/// Caller excludes reserved Engage slots and must never call this for an owner.
pub fn validate_authored_inventory(actual:&[String],authored:&[String])->Result<(),&'static str> {
    let mut actual=actual.to_vec();let mut authored=authored.to_vec();
    actual.sort();authored.sort();
    if actual!=authored{return Err("catalogue_initial_inventory_unexpected");}Ok(())
}
/// Native unit capabilities exclude the assigned job's flat base stats. Those
/// remain the game's responsibility; never write shared PersonData/JobData.
pub fn capabilities(plan:&RecruitPlan,offset:[i32;11],personal:[i32;11],base_growth:[i32;11],promoted_growth:[i32;11])->Result<[i32;11],&'static str> {
    plan.validate()?;
    capabilities_validated(plan,offset,personal,base_growth,promoted_growth)
}
/// Guest-only entry point; does not weaken permanent AP receipt validation.
pub fn guest_capabilities(plan:&RecruitPlan,offset:[i32;11],personal:[i32;11],base_growth:[i32;11],promoted_growth:[i32;11])->Result<[i32;11],&'static str> {
    plan.validate_guest()?;
    capabilities_validated(plan,offset,personal,base_growth,promoted_growth)
}
fn capabilities_validated(plan:&RecruitPlan,offset:[i32;11],personal:[i32;11],base_growth:[i32;11],promoted_growth:[i32;11])->Result<[i32;11],&'static str> {
    if offset.iter().any(|v|!(-127..=127).contains(v))
        ||personal.iter().any(|v|!(0..=255).contains(v))
        ||base_growth.iter().chain(&promoted_growth).any(|v|!(-127..=127).contains(v)) {return Err("catalogue_growth_invalid");}
    let total=plan.effective_level as i32-1;
    // A promoted arrival has 19 base-class increases, then promotion and the
    // remaining increases. A native 40-level class uses its own growth throughout.
    let low=base_growth_steps(plan.internal_level,total);
    let high=total-low;
    let mut out=[0;11];
    for i in 0..11 {
        let percent=personal[i]*total+base_growth[i]*low+promoted_growth[i]*high;
        let growth=((percent+50)/100).max(0);
        out[i]=(offset[i]+growth).clamp(if i==0 {1}else{0},127);
    }Ok(out)
}

pub fn base_growth_steps(internal_level:u8,total:i32)->i32 {
    match internal_level {
        20 => total.min(19),
        17 => total.min(17),
        _ => total,
    }
}
