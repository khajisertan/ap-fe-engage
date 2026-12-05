//! Campaign victory target and final battle access.
use crate::run::Run;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    StoryClears { required: u8 },
    ClearThroughChapter { chapter: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Progress {
    pub current: usize,
    pub required: u8,
}

impl Progress {
    pub fn final_battle_unlocked(self) -> bool {
        self.current >= usize::from(self.required)
    }
}

impl Goal {
    pub fn validate(self) -> Result<()> {
        match self {
            Self::StoryClears { required } if !(1..=25).contains(&required) =>
                Err("goal_story_threshold_out_of_range"),
            Self::ClearThroughChapter { chapter } if !(1..=25).contains(&chapter) =>
                Err("goal_victory_chapter_out_of_range"),
            _ => Ok(()),
        }
    }

    pub fn cutoff(self) -> Option<u8> {
        match self {
            Self::StoryClears { .. } => None,
            Self::ClearThroughChapter { chapter } => Some(chapter),
        }
    }

    pub fn final_battle_progress(self, run: &Run) -> Result<Progress> {
        let required = self.story_threshold()?;
        run.validate()?;
        Ok(Progress { current: run.distinct_story_clears(), required })
    }

    pub(crate) fn story_threshold(self) -> Result<u8> {
        let Self::StoryClears { required } = self else {
            return Err("Chapter 26 is outside this campaign");
        };
        self.validate()?;
        Ok(required)
    }
}

/// v17's base-game pool. Linked Emblem Alear counts as one unlock.
pub fn base_emblems() -> BTreeSet<String> {
    crate::catalogue::catalogue().emblems.iter()
        .filter(|row| matches!(row.adapter.as_str(), "god-pool" | "linked-pending"))
        .map(|row| row.id.clone())
        .collect()
}

pub fn enabled_emblems(contract: &crate::run::Contract) -> BTreeSet<String> {
    let mut ids = base_emblems();
    if contract.divine_paralogues() {
        ids.extend(crate::dlc_routes::bracelets().iter().map(|(emblem, _)| emblem.id.clone()));
    }
    ids
}
