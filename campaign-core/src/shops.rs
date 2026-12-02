//! Dedicated AP purchase stock, independent of native inventory.
use crate::{run::Run, Location};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const JSON: &str = include_str!("../../worlds/fe_engage/shop_catalog.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shop {
    Weapon,
    Item,
}

#[derive(Debug, Deserialize)]
pub struct Stock {
    #[serde(flatten)]
    pub location: Location,
    pub shop: Shop,
    pub story_clears: usize,
    pub price: u32,
}

#[derive(Deserialize)]
struct Catalogue {
    locations: Vec<Stock>,
}

pub fn catalogue() -> &'static [Stock] {
    static STOCK: OnceLock<Catalogue> = OnceLock::new();
    &STOCK.get_or_init(|| serde_json::from_str(JSON).expect("shopsanity catalogue")).locations
}

/// Native callbacks have ten fixed slots; reject edits that would retarget them.
pub fn validate_callback_layout(stock: &[Stock]) -> Result<(), &'static str> {
    if stock.len() != 10 || !stock.iter().enumerate().all(|(index, row)| {
        let shop = if index % 2 == 0 { Shop::Weapon } else { Shop::Item };
        let name = if shop == Shop::Weapon { "weapon" } else { "item" };
        row.location.code == 6310322 + index as i64
            && row.location.mission == 0
            && row.location.key == format!("shop.{name}.{}", index / 2 + 1)
            && row.shop == shop
    }) {
        return Err("Shop catalog differs from the ten native callback identities");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Locked,
    SoldOut,
    Available,
}

impl Stock {
    pub fn availability(&self, run: &Run) -> Option<Availability> {
        if !run.binding.contract.shopsanity()
            || !crate::mission::pre_goal_unlock(&run.binding.contract, self.story_clears)
        {
            return None;
        }
        let code = self.location.code;
        Some(if run.local_checks.contains(&code) || run.server_checks.contains(&code) {
            Availability::SoldOut
        } else if run.binding.contract.victory_chapter().is_some()
            && run.distinct_story_clears() < self.story_clears
        {
            Availability::Locked
        } else {
            Availability::Available
        })
    }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Debit {
    pub code: i64,
    pub before: u32,
    pub after: u32,
}

pub trait PurchaseBackend {
    fn gold(&mut self) -> Result<u32, &'static str>;
    fn set_gold(&mut self, gold: u32) -> Result<(), &'static str>;
    fn begin_debit(&mut self, debit: Debit) -> Result<(), &'static str>;
    fn clear_debit(&mut self) -> Result<(), &'static str>;
    /// False means a concurrent check made the row sold out without charging it.
    fn record_check(&mut self, code: i64) -> Result<bool, &'static str>;
}

pub const RECOVERY: &str = "Shop purchase needs recovery. Close without saving and load a known-good save.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Purpose {
    Purchase,
    LegacyPurchase,
    Settlement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    debit: Debit,
    purpose: Purpose,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    binding: String,
    paid: BTreeMap<i64, u32>,
    pending: Option<Pending>,
}

impl Account {
    pub fn load(body: Option<&str>, run: &Run) -> Result<Self, &'static str> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Legacy {
            binding: String,
            debit: Debit,
        }
        let account = match body {
            None | Some("clear") => Self { binding: run.binding.id(), paid: BTreeMap::new(), pending: None },
            Some(body) if body.len() <= 2048 => match serde_json::from_str(body) {
                Ok(account) => account,
                Err(_) => {
                    let legacy: Legacy = serde_json::from_str(body).map_err(|_| RECOVERY)?;
                    Self {
                        binding: legacy.binding,
                        paid: BTreeMap::new(),
                        pending: Some(Pending { debit: legacy.debit, purpose: Purpose::LegacyPurchase }),
                    }
                }
            },
            _ => return Err(RECOVERY),
        };
        account.validate(run)?;
        Ok(account)
    }

    fn validate(&self, run: &Run) -> Result<(), &'static str> {
        if self.binding != run.binding.id() || !run.binding.contract.shopsanity() {
            return Err(RECOVERY);
        }
        for (code, amount) in &self.paid {
            if *amount == 0 || run.shop_purchases.get(code).is_none_or(|price| amount > price) {
                return Err(RECOVERY);
            }
        }
        if let Some(Pending { debit, purpose }) = self.pending {
            let recorded_price = run.shop_purchases.get(&debit.code).copied();
            let price = recorded_price.or_else(|| catalogue().iter()
                .find(|stock| stock.location.code == debit.code).map(|stock| stock.price))
                .ok_or(RECOVERY)?;
            let amount = debit.before.checked_sub(debit.after).filter(|amount| *amount != 0).ok_or(RECOVERY)?;
            let paid = self.paid.get(&debit.code).copied().unwrap_or(0);
            if debit.before > crate::resources::cap_200("gold")? || match purpose {
                Purpose::Purchase | Purpose::LegacyPurchase => amount != price || paid != 0,
                Purpose::Settlement => recorded_price.is_none() || amount > price - paid,
            } {
                return Err(RECOVERY);
            }
        }
        Ok(())
    }

    pub fn outstanding(&self, run: &Run) -> u32 {
        run.shop_purchases.iter().map(|(code, price)| price - self.paid.get(code).copied().unwrap_or(0)).sum()
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn stage_purchase(&mut self, debit: Debit) -> Result<(), &'static str> {
        if self.pending.is_some() {
            return Err(RECOVERY);
        }
        self.pending = Some(Pending { debit, purpose: Purpose::Purchase });
        Ok(())
    }

    pub fn stage_settlement(&mut self, run: &Run, gold: u32) -> Result<bool, &'static str> {
        if self.pending.is_some() {
            return Err(RECOVERY);
        }
        for (code, price) in &run.shop_purchases {
            let unpaid = price - self.paid.get(code).copied().unwrap_or(0);
            let amount = gold.min(unpaid);
            if amount != 0 {
                self.pending = Some(Pending {
                    debit: Debit { code: *code, before: gold, after: gold - amount },
                    purpose: Purpose::Settlement,
                });
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Resolve a staged write from either its before or after gold balance.
    /// The caller must apply the returned balance before saving the cleared marker.
    pub fn resolve_pending(&mut self, run: &Run, gold: u32) -> Result<Option<u32>, &'static str> {
        self.validate(run)?;
        let Some(Pending { debit, purpose }) = self.pending else { return Ok(None); };
        if gold != debit.before && gold != debit.after {
            return Err(RECOVERY);
        }
        let tracked = run.shop_purchases.contains_key(&debit.code);
        let committed = tracked || (purpose == Purpose::LegacyPurchase && run.local_checks.contains(&debit.code));
        if tracked {
            *self.paid.entry(debit.code).or_default() += debit.before - debit.after;
        }
        self.pending = None;
        Ok(Some(if committed { debit.after } else { debit.before }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purchase {
    Bought(Debit),
    SoldOut,
}

pub fn quote(run: &Run, stock: &Stock, gold: u32) -> Result<u32, &'static str> {
    match stock.availability(run) {
        Some(Availability::Available) => (),
        Some(Availability::SoldOut) => return Err("This AP stock is sold out."),
        Some(Availability::Locked) => return Err("Clear more story chapters to unlock this stock."),
        None => return Err("Shopsanity is disabled for this campaign."),
    }
    if gold > crate::resources::cap_200("gold")? {
        return Err("Invalid gold balance.");
    }
    gold.checked_sub(stock.price).ok_or("Not enough gold.")
}

/// All fallible steps after staging leave recovery armed unless a verified
/// refund or commit succeeds.
pub fn purchase(run: &Run, stock: &Stock, backend: &mut impl PurchaseBackend) -> Result<Purchase, &'static str> {
    let before = backend.gold()?;
    let after = quote(run, stock, before)?;
    let debit = Debit { code: stock.location.code, before, after };
    backend.begin_debit(debit)?;

    backend.set_gold(after).map_err(|_| RECOVERY)?;
    if backend.gold() != Ok(after) {
        return Err(RECOVERY);
    }
    let recorded = backend.record_check(debit.code).map_err(|_| RECOVERY)?;
    if !recorded {
        backend.set_gold(before).map_err(|_| RECOVERY)?;
        if backend.gold() != Ok(before) {
            return Err(RECOVERY);
        }
    }
    backend.clear_debit().map_err(|_| RECOVERY)?;
    Ok(if recorded { Purchase::Bought(debit) } else { Purchase::SoldOut })
}
