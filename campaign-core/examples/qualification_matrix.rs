//! Read-only host witnesses for each class/level compatibility group.
use engage_ap_campaign_core::catalogue::{catalogue,plan,ClassOptions};
use std::collections::BTreeMap;
fn main(){
    let c=catalogue();let mut witnesses=BTreeMap::new();
    for n in 0..32 {let seed=format!("qualification-{n}");
        for person in &c.characters {for random in [false,true] {for count in [0,9,10,25] {
            let p=plan(&seed,0,&person.id,ClassOptions{randomize_characters:random,randomize_alear:random, include_uniques: false},&(1..=count).collect::<Vec<_>>()).unwrap();
            witnesses.entry((p.class.clone(),p.effective_level)).or_insert(serde_json::json!({"seed":seed,"randomized":random,"clear_count":count,"plan":p}));
        }}}
    }
    assert!(c.classes.iter().all(|j|witnesses.keys().any(|(id,_)|id==&j.id)));
    let alear=&c.characters.iter().find(|p|p.code.is_none()).unwrap().id;
    let toggles=[(false,false),(false,true),(true,false),(true,true)].into_iter().map(|(randomize_characters,randomize_alear)|{
        let options=ClassOptions{randomize_characters,randomize_alear,include_uniques:false};serde_json::json!({"options":options,"plan":plan("alear-bootstrap-reference",0,alear,options,&[]).unwrap()})
    }).collect::<Vec<_>>();
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"class_count":c.classes.len(),"witnesses":witnesses.values().collect::<Vec<_>>(),"alear_toggle_reference":toggles,"scope":"host references only; zero mission credit or native mutation"})).unwrap());
}
