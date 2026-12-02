//! Shared with APWorld and campaign core, including desktop-only diagnostics.
pub fn max_receipts()->usize {
    static LIMIT:std::sync::OnceLock<usize>=std::sync::OnceLock::new();
    *LIMIT.get_or_init(||serde_json::from_str::<serde_json::Value>(include_str!("../../worlds/fe_engage/receipt_policy.json"))
        .expect("authored receipt policy")["max_receipts"].as_u64().expect("receipt count") as usize)
}
