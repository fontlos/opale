//! Fine-grained reactive runtime for Opale.
//!
//! `opale-reactive` provides an owned, single-threaded (`!Send`), zero-`unsafe`
//! reactive runtime built on generational arenas and scoped thread-local entry.
//! Batch 5a provides [`ReactiveRuntime`], [`ScopeId`], and [`Signal`]; Batch 5b
//! adds push-pull glitch-free `Memo`, `Effect`, `batch`, and `untracked`.

mod arena;
mod runtime;
mod signal;

pub use runtime::{ReactiveRuntime, ScopeId};
pub use signal::Signal;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    use super::*;

    #[test]
    fn signal_is_copy_even_for_non_copy_payloads() {
        fn assert_copy<T: Copy>() {}

        assert_copy::<ScopeId>();
        assert_copy::<Signal<String>>();
        assert_copy::<Signal<Vec<u8>>>();
    }

    #[test]
    fn signal_read_write_update_and_set_if_changed() {
        let rt = ReactiveRuntime::new();
        rt.enter(|| {
            let count = rt.root_scope().signal(10_i32);
            assert_eq!(count.get(), 10);
            assert_eq!(count.version(), 0);

            count.set(20);
            assert_eq!(count.get(), 20);
            assert_eq!(count.version(), 1);

            assert!(!count.set_if_changed(20));
            assert_eq!(count.version(), 1);

            assert!(count.set_if_changed(25));
            assert_eq!(count.get(), 25);
            assert_eq!(count.version(), 2);

            count.update(|v| *v += 5);
            assert_eq!(count.get(), 30);
            assert_eq!(count.version(), 3);
        });
    }

    #[test]
    fn split_buckets_allow_nested_access_to_other_signals_inside_with() {
        let rt = ReactiveRuntime::new();
        rt.enter(|| {
            let scope = rt.root_scope();
            let a = scope.signal("hello".to_owned());
            let b = scope.signal(1_i32);

            let combined = a.with(|text| {
                let before = b.get();
                b.set(before + 10);
                format!("{text}:{}", b.get())
            });

            assert_eq!(combined, "hello:11");
        });
    }

    #[test]
    fn writing_same_signal_while_borrowed_panics_cleanly() {
        let rt = ReactiveRuntime::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            rt.enter(|| {
                let s = rt.root_scope().signal(1_i32);
                s.with(|_| {
                    s.set(2);
                });
            });
        }));
        assert!(result.is_err());

        // panic 后 enter 栈应已自动恢复, 运行时仍可正常使用.
        rt.enter(|| {
            let ok = rt.root_scope().signal(42);
            assert_eq!(ok.get(), 42);
        });
    }

    #[test]
    fn scope_dispose_runs_cleanups_bottom_up_lifo_and_drops_values() {
        struct DropCounter(Rc<RefCell<usize>>);
        impl Drop for DropCounter {
            fn drop(&mut self) {
                *self.0.borrow_mut() += 1;
            }
        }

        let rt = ReactiveRuntime::new();
        let order = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let drops = Rc::new(RefCell::new(0_usize));

        rt.enter(|| {
            let parent = rt.root_scope().child();
            let child_a = parent.child();
            let child_b = parent.child();

            let s_parent = parent.signal(DropCounter(Rc::clone(&drops)));
            let s_child = child_b.signal("ephemeral".to_owned());

            let log = Rc::clone(&order);
            parent.on_cleanup(move || log.borrow_mut().push("parent-1"));
            let log = Rc::clone(&order);
            parent.on_cleanup(move || log.borrow_mut().push("parent-2"));
            let log = Rc::clone(&order);
            child_a.on_cleanup(move || log.borrow_mut().push("child-a"));
            let log = Rc::clone(&order);
            child_b.on_cleanup(move || log.borrow_mut().push("child-b"));

            assert!(parent.is_alive());
            assert!(s_child.is_alive());

            parent.dispose();
            // 重复 dispose 必须幂等安全.
            parent.dispose();

            assert!(!parent.is_alive());
            assert!(!child_a.is_alive());
            assert!(!child_b.is_alive());
            assert!(!s_parent.is_alive());
            assert!(!s_child.is_alive());
            assert_eq!(s_child.try_get(), None);
        });

        assert_eq!(
            *order.borrow(),
            vec!["child-b", "child-a", "parent-2", "parent-1"]
        );
        assert_eq!(*drops.borrow(), 1);
        assert_eq!(rt.live_signal_count(), 0);
        assert_eq!(rt.live_scope_count(), 1); // 仅剩 root_scope.
    }

    #[test]
    fn runtimes_are_isolated_and_support_nested_enter() {
        let rt_a = ReactiveRuntime::new();
        let rt_b = ReactiveRuntime::new();

        let sig_a = rt_a.enter(|| rt_a.root_scope().signal(100));
        let sig_b = rt_b.enter(|| rt_b.root_scope().signal(200));

        rt_a.enter(|| {
            assert_eq!(sig_a.get(), 100);
            assert_eq!(sig_b.try_get(), None);

            rt_b.enter(|| {
                assert_eq!(sig_b.get(), 200);
                assert_eq!(sig_a.try_get(), None);
            });

            // 退出嵌套 rt_b 后自动恢复到 rt_a.
            assert_eq!(sig_a.get(), 100);
        });

        // 离开所有 enter 后 try_get 安全返回 None.
        assert_eq!(sig_a.try_get(), None);
    }

    #[test]
    fn accessing_signal_from_wrong_runtime_panics() {
        let rt_a = ReactiveRuntime::new();
        let rt_b = ReactiveRuntime::new();
        let sig_a = rt_a.enter(|| rt_a.root_scope().signal(1));

        let result = catch_unwind(AssertUnwindSafe(|| {
            rt_b.enter(|| {
                let _ = sig_a.get();
            });
        }));
        assert!(result.is_err());
    }
}
