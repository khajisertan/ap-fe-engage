//! Passive game-thread trace for remaining linked expiry/load/exit qualification.
//! Stores scalar JSON only; never retains managed objects or changes game state.
#[cfg(feature="diagnostic-inspection")]
mod native {
    use engage::app::{gameuserdata::{GameUserData,IGameUserDataMethods},
        singletonclass_1::ISingletonClass_1Methods,unit::{IUnitMethods,Unit_Status},
        unitpool::UnitPool,persondata::IPersonDataMethods,jobdata::IJobDataMethods,godunit::IGodUnitMethods};
    use engage_ap_runtime::worker;
    use serde_json::json;
    use std::{sync::Mutex,time::{Instant,Duration}};
    use unity::Cast;
    static LAST:Mutex<(Option<Instant>,Option<String>)>=Mutex::new((None,None));
    pub fn reset(){if let Ok(mut last)=LAST.try_lock(){*last=(None,None);}}
    pub fn poll(){
        if crate::guest_rewind::held(){return;}
        if !crate::native_toasts::gamedata_ready()||!crate::missions::enabled(){return;}
        {let Ok(mut last)=LAST.try_lock()else{return};if last.0.is_some_and(|t|t.elapsed()<Duration::from_secs(1)){return;}last.0=Some(Instant::now());}
        let user=GameUserData::get_instance();if user.is_null(){return;}
        let sequence=user.get_sequence().value;if !matches!(sequence,3|4){return;}
        let Ok((run,state))=crate::general_grants::mission_snapshot(false)else{return};
        let Ok(owned)=state.ownership(&run)else{return};
        let pool=UnitPool::s_units();if pool.is_null(){return;}
        let mut units=std::collections::BTreeMap::new();
        for unit in pool.iter().filter(|u|!u.is_null()){
            let p=unit.get_person();if p.is_null()||p.get_pid().is_null(){continue;}
            let pid=p.get_pid().to_string();if !owned.characters.contains(&pid)||!matches!(unit.get_force_type().value,0|2|3){continue;}
            let job=unit.get_job();
            // An action/scene callback can observe a partly initialized unit.
            // Preserve its identity without querying capabilities until ready.
            if job.is_null(){units.insert(unit.get_index(),json!({"pid":pid,"index":unit.get_index(),"available":false}));continue;}
            let god=unit.get_god_unit();let partner=unit.get_engage_link_unit();
            let partner_pid=if partner.is_null()||partner.get_person().is_null()||partner.get_person().get_pid().is_null(){None}else{Some(partner.get_person().get_pid().to_string())};
            // Key by physical pool index so an unexpected duplicate PID is
            // retained in evidence rather than hiding the earlier object.
            units.insert(unit.get_index(),json!({"pid":pid,"index":unit.get_index(),"force":unit.get_force_type().value,"on_map":unit.is_on_map(),
                "class":if job.is_null(){None}else{Some(job.get_jid().to_string())},"hp":unit.get_hp(),"max_hp":unit.get_capability(0,true),
                "engaging":unit.is_engaging_2(),"partner":partner_pid,
                "emblem":if god.is_null(){None}else{Some(god.get_gid().to_string())},
                "must_sortie":unit.check_status(Unit_Status::must_sortie())}));
        }
        // Authority/scene changes are observations, never inferred delivery or
        // link-end reasons. Unchanged samples do not fill the bounded log.
        let body=json!({"binding":run.binding.key(),"mission":crate::routing::active_mission(),"sequence":sequence,"acked":state.applied_count(),"units":units});
        let encoded=body.to_string();let Ok(mut last)=LAST.try_lock()else{return};
        if last.1.as_ref()==Some(&encoded){return;}
        last.1=Some(encoded);drop(last);
        worker::log("ph06_linked_lifecycle",body);
    }
}
#[cfg(feature="diagnostic-inspection")]pub use native::*;
#[cfg(not(feature="diagnostic-inspection"))]pub fn reset(){}
#[cfg(not(feature="diagnostic-inspection"))]pub fn poll(){}
