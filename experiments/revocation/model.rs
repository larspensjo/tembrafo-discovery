// Single-owner model. Only a trusted completion handler consumes the device token.
#[derive(Default)]
struct Region {
    data: Option<Vec<u8>>,
    in_flight: usize,
}

struct Completion;

impl Region {
    fn read(&self) -> Option<&[u8]> {
        self.data.as_deref()
    }

    fn discard(&mut self) -> bool {
        if self.in_flight != 0 {
            return false;
        }
        self.data = None;
        true
    }

    fn submit(&mut self) -> Option<Completion> {
        self.data.as_ref()?;
        self.in_flight += 1;
        Some(Completion)
    }

    fn completed(&mut self, _token: Completion) {
        self.in_flight -= 1;
    }
}

fn main() {
    let mut region = Region { data: Some(vec![42]), in_flight: 0 };
    let guard = region.read().unwrap();
    #[cfg(invalid_borrow)]
    region.discard();
    assert_eq!(guard, &[42]);
    let first = region.submit().unwrap();
    let second = region.submit().unwrap();
    assert!(!region.discard());
    region.completed(first);
    #[cfg(double_completion)]
    region.completed(first);
    assert!(!region.discard());
    region.completed(second);
    assert!(region.discard());
    assert!(region.read().is_none() && region.submit().is_none());
    region.data = Some(vec![7]);
    assert_eq!(region.read(), Some([7].as_slice()));
    #[cfg(drop_in_flight)]
    {
        let mut busy = Region { data: Some(vec![1]), in_flight: 0 };
        let _pending = busy.submit().unwrap();
        drop(busy);
    }
    #[cfg(wrong_region)]
    {
        let mut a = Region { data: Some(vec![1]), in_flight: 0 };
        let mut b = Region { data: Some(vec![2]), in_flight: 0 };
        let from_a = a.submit().unwrap();
        let _from_b = b.submit().unwrap();
        b.completed(from_a);
        assert!(b.discard());
    }
}
