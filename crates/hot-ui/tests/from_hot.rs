//! `HotValue::from_hot` of the std types: arrays and tuples convert back only at their length.

use hot_ui::{HotVal, HotValue};

#[test]
fn arrays_and_tuples_convert_back_only_at_their_length() {
    let l = |v: Vec<i64>| HotVal::list(v.into_iter().map(HotVal::Int).collect());
    assert_eq!(<[u8; 2]>::from_hot(&l(vec![1, 2])), Some([1, 2]));
    assert_eq!(<[u8; 2]>::from_hot(&l(vec![1, 2, 3])), None);
    assert_eq!(<[u8; 2]>::from_hot(&l(vec![1, 300])), None);
    assert_eq!(<[f32; 0]>::from_hot(&l(vec![])), Some([]));
    let t = HotVal::tuple(vec![HotVal::Int(1), HotVal::Bool(true)]);
    assert_eq!(<(i32, bool)>::from_hot(&t), Some((1, true)));
    assert_eq!(<(i32,)>::from_hot(&t), None);
    assert_eq!(
        <Box<[char; 1]>>::from_hot(&HotVal::list(vec![HotVal::Char('x')])),
        Some(Box::new(['x']))
    );
}
