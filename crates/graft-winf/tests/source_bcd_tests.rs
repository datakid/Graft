use graft_winf::{canonical_bytes, StoreKey, StoreValue};

fn value(name: &str, kind: u32, data: &[u8]) -> StoreValue {
    StoreValue {
        name: name.to_string(),
        kind,
        data: data.to_vec(),
    }
}

fn key(name: &str, values: Vec<StoreValue>, subkeys: Vec<StoreKey>) -> StoreKey {
    StoreKey {
        name: name.to_string(),
        values,
        subkeys,
    }
}

fn sample() -> StoreKey {
    key(
        "BCD00000000",
        vec![value("a", 1, b"one"), value("b", 3, b"two")],
        vec![
            key(
                "Description",
                vec![value("System", 4, &[1, 0, 0, 0])],
                vec![],
            ),
            key("Objects", vec![], vec![key("{x}", vec![], vec![])]),
        ],
    )
}

fn assert_differs(change: impl FnOnce(&mut StoreKey)) {
    let mut changed = sample();
    change(&mut changed);
    assert_ne!(canonical_bytes(&changed), canonical_bytes(&sample()));
}

#[test]
fn u_srcbcd_the_order_of_enumeration_does_not_matter() {
    let mut reordered = sample();
    reordered.values.reverse();
    reordered.subkeys.reverse();
    assert_eq!(canonical_bytes(&reordered), canonical_bytes(&sample()));
}

#[test]
fn u_srcbcd_duplicate_value_names_do_not_make_the_order_matter() {
    let first = key("k", vec![value("a", 1, b"x"), value("a", 1, b"y")], vec![]);
    let second = key("k", vec![value("a", 1, b"y"), value("a", 1, b"x")], vec![]);
    assert_eq!(canonical_bytes(&first), canonical_bytes(&second));
    let first = key("k", vec![value("a", 1, b"x"), value("a", 2, b"x")], vec![]);
    let second = key("k", vec![value("a", 2, b"x"), value("a", 1, b"x")], vec![]);
    assert_eq!(canonical_bytes(&first), canonical_bytes(&second));
}

#[test]
fn u_srcbcd_each_changed_name_changes_the_bytes() {
    assert_differs(|store| store.name.push('1'));
    assert_differs(|store| store.values[0].name.push('1'));
    assert_differs(|store| store.subkeys[0].name.push('1'));
    assert_differs(|store| store.subkeys[1].subkeys[0].name.push('1'));
}

#[test]
fn u_srcbcd_a_changed_type_changes_the_bytes() {
    assert_differs(|store| store.values[0].kind = 2);
    assert_differs(|store| store.subkeys[0].values[0].kind = 11);
}

#[test]
fn u_srcbcd_each_changed_data_byte_changes_the_bytes() {
    for index in 0..3 {
        assert_differs(|store| store.values[0].data[index] ^= 1);
    }
    assert_differs(|store| store.values[0].data.push(0));
    assert_differs(|store| store.subkeys[0].values[0].data[3] = 1);
}

#[test]
fn u_srcbcd_added_and_removed_keys_and_values_change_the_bytes() {
    assert_differs(|store| store.values.push(value("c", 1, b"")));
    assert_differs(|store| {
        store.values.pop();
    });
    assert_differs(|store| store.subkeys.push(key("new", vec![], vec![])));
    assert_differs(|store| {
        store.subkeys.pop();
    });
    assert_differs(|store| store.subkeys[1].subkeys.clear());
}

#[test]
fn u_srcbcd_a_moved_boundary_changes_the_bytes() {
    let name_longer = key("k", vec![value("ab", 1, b"c")], vec![]);
    let data_longer = key("k", vec![value("a", 1, b"bc")], vec![]);
    assert_ne!(canonical_bytes(&name_longer), canonical_bytes(&data_longer));
    let one = key("k", vec![value("a", 1, b"bc")], vec![]);
    let split = key("ka", vec![value("", 1, b"bc")], vec![]);
    assert_ne!(canonical_bytes(&one), canonical_bytes(&split));
}

#[test]
fn u_srcbcd_a_subkey_is_not_its_sibling_or_its_parent() {
    let nested = key(
        "r",
        vec![],
        vec![key("a", vec![], vec![key("b", vec![], vec![])])],
    );
    let siblings = key(
        "r",
        vec![],
        vec![key("a", vec![], vec![]), key("b", vec![], vec![])],
    );
    assert_ne!(canonical_bytes(&nested), canonical_bytes(&siblings));
}

#[test]
fn u_srcbcd_the_encoding_of_one_value_is_exact() {
    let store = key("k", vec![value("n", 4, &[9])], vec![]);
    let mut expected = Vec::new();
    expected.extend_from_slice(&1u64.to_le_bytes());
    expected.push(b'k');
    expected.extend_from_slice(&1u64.to_le_bytes());
    expected.extend_from_slice(&1u64.to_le_bytes());
    expected.push(b'n');
    expected.extend_from_slice(&4u32.to_le_bytes());
    expected.extend_from_slice(&1u64.to_le_bytes());
    expected.push(9);
    expected.extend_from_slice(&0u64.to_le_bytes());
    assert_eq!(canonical_bytes(&store), expected);
}

#[test]
fn u_srcbcd_a_long_field_keeps_its_whole_length() {
    let store = key("k", vec![value("n", 3, &[7; 70_000])], vec![]);
    let encoded = canonical_bytes(&store);
    assert_eq!(encoded[30..38], 70_000u64.to_le_bytes());
    assert_eq!(encoded.len(), 38 + 70_000 + 8);
}
