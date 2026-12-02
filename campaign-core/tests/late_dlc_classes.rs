use engage_ap_campaign_core::{
    catalogue::{self, ClassOptions, CANNONEER, STANDARD_BLAST},
    run::{self, Binding, Run},
    NetworkItem,
};
use std::collections::{BTreeMap, BTreeSet};

const ENCHANTER: &str = "JID_エンチャント";
const RANDOMIZED: ClassOptions = ClassOptions {
    randomize_characters: true,
    randomize_alear: false, include_uniques: false,
};

#[test]
fn late_dlc_rolls_are_opt_in_and_pin_both_usable_kits() {
    let person = catalogue::catalogue().characters.iter().find(|p| p.name == "Diamant").unwrap();
    let early: Vec<_> = (1..=9).collect();
    let late: Vec<_> = (1..=10).collect();
    let mut found = BTreeSet::new();
    for n in 0..128 {
        let seed = format!("late-dlc-{n}");
        let legacy = catalogue::plan(&seed, 0, &person.id, RANDOMIZED, &late).unwrap();
        assert_eq!(legacy, catalogue::plan_receipt(&seed, 0, &person.id, RANDOMIZED, &late, false).unwrap());
        let early_plan = catalogue::plan(&seed, 0, &person.id, RANDOMIZED, &early).unwrap();
        assert_eq!(early_plan, catalogue::plan_receipt(&seed, 0, &person.id, RANDOMIZED, &early, true).unwrap());
        let native = catalogue::plan_receipt(&seed, 0, &person.id, ClassOptions::default(), &late, true).unwrap();
        assert_eq!(native.class, native.promoted_class.as_deref().unwrap());
        assert_eq!(native.base_class, person.native_class);

        let plan = catalogue::plan_receipt(&seed, 0, &person.id, RANDOMIZED, &late, true).unwrap();
        if !catalogue::is_late_dlc_class(&plan.class) {
            assert_eq!(plan, legacy);
            continue;
        }
        assert_eq!((plan.displayed_level, plan.internal_level), (1, 20));
        assert!(plan.validate_guest().is_err());
        if plan.class == CANNONEER {
            assert_eq!(plan.selected_weapon_mask, 1 << 9);
            assert_eq!(plan.kit, [STANDARD_BLAST, "IID_傷薬"]);
        } else {
            assert_eq!(plan.class, ENCHANTER);
            assert_eq!(plan.selected_weapon_mask, (1 << 5) | (1 << 8));
            assert_eq!(plan.kit.len(), 3);
        }
        if !found.insert(plan.class.clone()) {
            continue;
        }

        let binding = Binding {
            seed: "late-dlc-room".into(),
            team: 0,
            slot: 1,
            contract: engage_ap_campaign_core::run::Contract{contract_version:27,catalogue_version: 2,catalogue_sha256: engage_ap_campaign_core::contract_digest::current(),scope: "campaign".into(),stat_policy: "personal-class-rounded-v1".into(),randomize_dlc_classes: true,..engage_ap_campaign_core::run::Contract::current(&(seed),RANDOMIZED).unwrap()},
        };
        let mut run = Run::new(binding).unwrap();
        run.local_checks.extend((1..=10).map(|m| engage_ap_campaign_core::mission::completion_location(&run.binding.contract,m).unwrap().code));
        run.receive(0, &[NetworkItem { item: person.code.unwrap(), location: -1, player: 0, flags: 1 }]).unwrap();
        assert_eq!(run.pin_recruit(0).unwrap(), plan);
        let mut restored: Run = serde_json::from_str(&serde_json::to_string(&run).unwrap()).unwrap();
        assert_eq!(restored.pin_recruit(0).unwrap(), plan);
        restored.binding.contract.randomize_dlc_classes = false;
        assert_eq!(restored.validate().unwrap_err(), "campaign_plan_seed_conflict");
    }
    assert_eq!(found, [ENCHANTER.into(), CANNONEER.into()].into());
}
