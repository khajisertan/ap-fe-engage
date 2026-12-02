//! Narrow early-hub access policy. No mission clears, economy or purchases.
pub fn context(armed:bool,matching_policy_save:bool,sequence:i32,mission:u8)->bool{
 armed&&matching_policy_save&&sequence==4&&mission==0
}
pub fn facility(aid:&str)->bool{matches!(aid,"AID_武器屋"|"AID_道具屋"|"AID_錬成屋"|"AID_闘技場"|"AID_紋章士の間")}
pub fn merchant(aid:&str,locator:&str,chapter:&str,phase:i32,timezone:i32,flag:&str,any:&str)->bool{
 phase==0&&timezone==0&&flag.is_empty()&&any.is_empty()&&matches!((aid,locator,chapter),
 ("PID_武器屋","WeaponShop","M004")|("PID_道具屋","ItemShop","M004")|("PID_錬成屋","Blacksmith","M005"))
}
pub fn baseline_stock(condition:&str)->bool{condition=="M004"}
pub fn stock_condition(shop_scope:u8,condition:&str)->bool{matches!(shop_scope,1|2)&&baseline_stock(condition)}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn stock_gate_only_inside_item_or_weapon_buy_builder(){for scope in 0..=4{assert_eq!(stock_condition(scope,"M004"),matches!(scope,1|2));assert!(!stock_condition(scope,"M008"));assert!(!stock_condition(scope,"M004,CC_DLC"));}}
 #[test]fn no_access_outside_matching_idle_ap_hub(){for seq in 0..=7{for m in 0..=3{assert_eq!(context(true,true,seq,m),seq==4&&m==0);}}assert!(!context(false,true,4,0));assert!(!context(true,false,4,0));}
 #[test]fn only_exact_three_authored_merchants_override(){assert!(merchant("PID_武器屋","WeaponShop","M004",0,0,"",""));assert!(merchant("PID_道具屋","ItemShop","M004",0,0,"",""));assert!(merchant("PID_錬成屋","Blacksmith","M005",0,0,"",""));assert!(!merchant("PID_武器屋","WeaponShop","M004",1,0,"",""));assert!(!merchant("PID_武器屋","Other","M004",0,0,"",""));assert!(!merchant("PID_武器屋","WeaponShop","M004",0,1,"",""));assert!(!merchant("PID_武器屋","WeaponShop","M004",0,0,"story",""));assert!(!merchant("PID_武器屋","WeaponShop","M004",0,0,"","extra"));}
 #[test]fn optional_facilities_and_later_stock_remain_native(){assert!(facility("AID_闘技場"));assert!(!facility("AID_アクセサリ"));assert!(!facility("AID_料理"));assert!(baseline_stock("M004"));assert!(!baseline_stock("M008"));assert!(!baseline_stock("M004,CC_エンチャント"));}
}
