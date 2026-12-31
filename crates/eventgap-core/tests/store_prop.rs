//! Property invariants over the store merge (WORK-PROGRAM #45):
//! idempotence and dedupe-by-key hold for arbitrary inputs.

use eventgap_core::model::{fnv1a, id_from_hash, Map, RawItem, SourceKind};
use eventgap_core::store::merge_items;
use proptest::prelude::*;

fn item(key: String) -> RawItem {
    RawItem {
        id: eventgap_core::model::ItemId::new(id_from_hash(fnv1a(key.as_bytes()))),
        source: SourceKind::Gdelt,
        title: "t".to_owned(),
        external_key: key,
        url: None,
        summary: String::new(),
        published_day: Some(1),
        published_rfc3339: None,
        fetched_day: 2,
    }
}

proptest! {
    #[test]
    fn merge_is_idempotent(keys in prop::collection::vec("[a-z0-9]{1,24}", 0..24)) {
        let items: Vec<RawItem> = keys.iter().map(|k| item(format!("gdelt|{k}"))).collect();
        let (once, added_once) = merge_items(Map::new(), items.clone());
        let (twice, added_twice) = merge_items(once.clone(), items);
        prop_assert_eq!(added_twice, 0);
        prop_assert_eq!(once.len(), twice.len());
        prop_assert_eq!(added_once, once.len());
    }

    #[test]
    fn duplicate_keys_dedupe(a in "[a-z0-9]{1,24}") {
        let dup = vec![item(format!("gdelt|{a}")), item(format!("gdelt|{a}"))];
        let (merged, fresh) = merge_items(Map::new(), dup);
        prop_assert_eq!(fresh, 1);
        prop_assert_eq!(merged.len(), 1);
    }
}
