use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use super::*;

#[test]
fn handles_are_copy_even_for_non_copy_payloads() {
    fn assert_copy<T: Copy>() {}

    assert_copy::<ScopeId>();
    assert_copy::<EffectId>();
    assert_copy::<Signal<String>>();
    assert_copy::<ReadSignal<String>>();
    assert_copy::<Memo<String>>();
}

#[test]
fn signal_read_write_update_and_set_if_changed() {
    let rt = ReactiveRuntime::new();
    rt.enter(|| {
        let mut count = rt.root_scope().create_signal(10_i32);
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
        let a = scope.create_signal("hello".to_owned());
        let mut b = scope.create_signal(1_i32);

        let combined = a.with(|text| {
            let before = b.get();
            b.set(before + 10);
            format!("{text}:{}", b.get())
        });

        assert_eq!(combined, "hello:11");
    });
}

#[test]
fn diamond_graph_is_glitch_free_and_evaluates_once() {
    let rt = ReactiveRuntime::new();
    let observed = Rc::new(RefCell::new(Vec::<(i32, i32)>::new()));
    let d_runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut a = s.create_signal(1_i32);
        let b = s.create_memo(move || a.get() * 2);
        let c = s.create_memo(move || a.get() * 10);

        let d_counter = Rc::clone(&d_runs);
        let d = s.create_memo(move || {
            *d_counter.borrow_mut() += 1;
            (b.get(), c.get())
        });

        let log = Rc::clone(&observed);
        s.create_effect(move || {
            log.borrow_mut().push(d.get());
        });

        assert_eq!(*observed.borrow(), vec![(2, 10)]);
        assert_eq!(*d_runs.borrow(), 1);

        a.set(3);
        assert_eq!(*observed.borrow(), vec![(2, 10), (6, 30)]);
        assert_eq!(*d_runs.borrow(), 2);
    });
}

#[test]
fn memo_equality_short_circuits_downstream_effects() {
    let rt = ReactiveRuntime::new();
    let effect_runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut count = s.create_signal(1_i32);
        let is_positive = s.create_memo(move || count.get() > 0);

        let runs = Rc::clone(&effect_runs);
        s.create_effect(move || {
            let _ = is_positive.get();
            *runs.borrow_mut() += 1;
        });

        assert_eq!(*effect_runs.borrow(), 1);

        // 1 -> 5 仍为正数, Memo 值未变, 下游 Effect 不得重跑.
        count.set(5);
        assert_eq!(*effect_runs.borrow(), 1);

        // 5 -> -1 符号翻转, Effect 运行一次.
        count.set(-1);
        assert_eq!(*effect_runs.borrow(), 2);
    });
}

#[test]
fn dynamic_branch_switches_unsubscribe_stale_dependencies() {
    let rt = ReactiveRuntime::new();
    let log = Rc::new(RefCell::new(Vec::<i32>::new()));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut flag = s.create_signal(true);
        let mut a = s.create_signal(10);
        let mut b = s.create_signal(20);

        let out = Rc::clone(&log);
        s.create_effect(move || {
            let value = if flag.get() { a.get() } else { b.get() };
            out.borrow_mut().push(value);
        });

        assert_eq!(*log.borrow(), vec![10]);
        // 当前未订阅 b, 修改 b 不触发 Effect.
        b.set(21);
        assert_eq!(*log.borrow(), vec![10]);

        // 切换分支后应订阅 b 并退订 a.
        flag.set(false);
        assert_eq!(*log.borrow(), vec![10, 21]);

        a.set(11);
        assert_eq!(*log.borrow(), vec![10, 21]);
        assert_eq!(rt.signal_subscriber_count(a), 0);
        assert_eq!(rt.signal_subscriber_count(b), 1);

        b.set(22);
        assert_eq!(*log.borrow(), vec![10, 21, 22]);
    });
}

#[test]
fn batch_coalesces_multiple_writes_and_supports_nesting() {
    let rt = ReactiveRuntime::new();
    let runs = Rc::new(RefCell::new(Vec::<i32>::new()));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut a = s.create_signal(1);
        let mut b = s.create_signal(2);

        let log = Rc::clone(&runs);
        s.create_effect(move || {
            log.borrow_mut().push(a.get() + b.get());
        });

        assert_eq!(*runs.borrow(), vec![3]);

        batch(|| {
            a.set(10);
            batch(|| {
                b.set(20);
                a.set(100);
            });
            // 内层 batch 结束时尚未到外层边界, Effect 还不应执行.
            assert_eq!(*runs.borrow(), vec![3]);
        });

        assert_eq!(*runs.borrow(), vec![3, 120]);
    });
}

#[test]
fn untracked_reads_do_not_subscribe() {
    let rt = ReactiveRuntime::new();
    let runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut tracked = s.create_signal(1);
        let mut ignored = s.create_signal(100);

        let count = Rc::clone(&runs);
        s.create_effect(move || {
            let _ = tracked.get();
            let _ = ignored.get_untracked();
            let _ = untracked(|| ignored.get());
            *count.borrow_mut() += 1;
        });

        assert_eq!(*runs.borrow(), 1);
        ignored.set(200);
        assert_eq!(*runs.borrow(), 1);
        tracked.set(2);
        assert_eq!(*runs.borrow(), 2);
    });
}

#[test]
fn effect_creation_order_is_deterministic() {
    let rt = ReactiveRuntime::new();
    let order = Rc::new(RefCell::new(Vec::<usize>::new()));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut trigger = s.create_signal(0);

        for id in 1..=3 {
            let log = Rc::clone(&order);
            s.create_effect(move || {
                let _ = trigger.get();
                log.borrow_mut().push(id);
            });
        }

        order.borrow_mut().clear();
        trigger.set(1);
    });

    assert_eq!(*order.borrow(), vec![1, 2, 3]);
}

#[test]
fn effect_self_write_runs_in_next_iteration_and_detects_cycles() {
    let rt = ReactiveRuntime::new();
    rt.enter(|| {
        let s = rt.root_scope();
        let mut n = s.create_signal(0);

        s.create_effect(move || {
            let current = n.get();
            if current < 3 {
                n.set(current + 1);
            }
        });

        assert_eq!(n.get(), 3);
    });

    // 无限循环写入必须触发上限保护并保持 runtime 可恢复.
    let cycle_rt = ReactiveRuntime::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        cycle_rt.enter(|| {
            let mut x = cycle_rt.root_scope().create_signal(0);
            cycle_rt.root_scope().create_effect(move || {
                x.set(x.get() + 1);
            });
        });
    }));
    assert!(result.is_err());

    cycle_rt.enter(|| {
        let healthy = cycle_rt.root_scope().create_signal(7);
        assert_eq!(healthy.get(), 7);
    });
}

#[test]
fn scope_dispose_unsubscribes_effects_and_memos_with_zero_leaks() {
    let rt = ReactiveRuntime::new();
    let child_runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let root = rt.root_scope();
        let mut parent_sig = root.create_signal(1);

        let child = root.child();
        let derived = child.create_memo(move || parent_sig.get() * 2);
        let runs = Rc::clone(&child_runs);
        let eff = child.create_effect(move || {
            let _ = derived.get();
            *runs.borrow_mut() += 1;
        });

        assert_eq!(*child_runs.borrow(), 1);
        assert_eq!(rt.signal_subscriber_count(parent_sig), 1);
        assert!(eff.is_alive());
        assert!(derived.is_alive());

        child.dispose();

        assert!(!eff.is_alive());
        assert!(!derived.is_alive());
        assert_eq!(derived.try_get(), None);
        assert_eq!(rt.signal_subscriber_count(parent_sig), 0);
        assert_eq!(rt.live_memo_count(), 0);
        assert_eq!(rt.live_effect_count(), 0);

        parent_sig.set(2);
        assert_eq!(*child_runs.borrow(), 1);
    });
}

#[test]
fn effect_dispose_cancels_single_effect_safely() {
    let rt = ReactiveRuntime::new();
    let runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let s = rt.root_scope();
        let mut sig = s.create_signal(0);
        let counter = Rc::clone(&runs);
        let eff = s.create_effect(move || {
            let _ = sig.get();
            *counter.borrow_mut() += 1;
        });

        assert_eq!(*runs.borrow(), 1);
        eff.dispose();
        eff.dispose();
        assert!(!eff.is_alive());
        assert_eq!(rt.signal_subscriber_count(sig), 0);

        sig.set(1);
        assert_eq!(*runs.borrow(), 1);
    });
}

#[test]
fn effect_panic_restores_runtime_tracking_and_flushing_state() {
    let rt = ReactiveRuntime::new();
    let s = rt.root_scope();
    let mut boom = rt.enter(|| s.create_signal(false));

    let panicked = catch_unwind(AssertUnwindSafe(|| {
        rt.enter(|| {
            s.create_effect(move || {
                if boom.get() {
                    panic!("intentional effect panic");
                }
            });
            boom.set(true);
        });
    }));
    assert!(panicked.is_err());

    // panic 后 runtime 不应卡在 flushing 状态, 新建 Signal/Effect 仍正常工作.
    rt.enter(|| {
        let ok_runs = Rc::new(RefCell::new(0_usize));
        let mut sig = s.create_signal(1);
        let c = Rc::clone(&ok_runs);
        s.create_effect(move || {
            let _ = sig.get();
            *c.borrow_mut() += 1;
        });
        sig.set(2);
        assert_eq!(*ok_runs.borrow(), 2);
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

        let s_parent = parent.create_signal(DropCounter(Rc::clone(&drops)));
        let s_child = child_b.create_signal("ephemeral".to_owned());

        let log = Rc::clone(&order);
        parent.on_cleanup(move || log.borrow_mut().push("parent-1"));
        let log = Rc::clone(&order);
        parent.on_cleanup(move || log.borrow_mut().push("parent-2"));
        let log = Rc::clone(&order);
        child_a.on_cleanup(move || log.borrow_mut().push("child-a"));
        let log = Rc::clone(&order);
        child_b.on_cleanup(move || log.borrow_mut().push("child-b"));

        parent.dispose();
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
    assert_eq!(rt.live_scope_count(), 1);
}

#[test]
fn runtimes_are_isolated_and_support_nested_enter() {
    let rt_a = ReactiveRuntime::new();
    let rt_b = ReactiveRuntime::new();

    let sig_a = rt_a.enter(|| rt_a.root_scope().create_signal(100));
    let sig_b = rt_b.enter(|| rt_b.root_scope().create_signal(200));

    rt_a.enter(|| {
        assert_eq!(sig_a.get(), 100);
        assert_eq!(sig_b.try_get(), None);

        rt_b.enter(|| {
            assert_eq!(sig_b.get(), 200);
            assert_eq!(sig_a.try_get(), None);
        });

        assert_eq!(sig_a.get(), 100);
    });
}

#[test]
fn implicit_owner_scope_binds_free_functions_and_restores_nested_runs() {
    let rt = ReactiveRuntime::new();
    let cleaned = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let observed = Rc::new(RefCell::new(Vec::<i32>::new()));

    rt.enter(|| {
        let root = rt.root_scope();
        assert_eq!(current_scope(), root);

        let mut root_sig = create_signal(10_i32);
        let child = root.child();

        let (mut child_sig, child_memo, child_eff, grand_sig) = child.run(|| {
            assert_eq!(current_scope(), child);

            let c_sig = create_signal(1_i32);
            let c_memo = create_memo(move || root_sig.get() + c_sig.get());
            let log = Rc::clone(&observed);
            let c_eff = create_effect(move || {
                log.borrow_mut().push(c_memo.get());
            });
            let c_clean = Rc::clone(&cleaned);
            on_cleanup(move || c_clean.borrow_mut().push("child"));

            let grandchild = current_scope().child();
            let g_sig = grandchild.run(|| {
                assert_eq!(current_scope(), grandchild);
                let g_clean = Rc::clone(&cleaned);
                on_cleanup(move || g_clean.borrow_mut().push("grandchild"));
                create_signal(99_i32)
            });

            // 退出孙作用域后应恢复为 child.
            assert_eq!(current_scope(), child);
            (c_sig, c_memo, c_eff, g_sig)
        });

        // 退出子作用域后应恢复为 root.
        assert_eq!(current_scope(), root);
        assert_eq!(*observed.borrow(), vec![11]);

        child_sig.set(5);
        assert_eq!(*observed.borrow(), vec![11, 15]);
        assert!(grand_sig.is_alive());

        child.dispose();

        assert!(!child_sig.is_alive());
        assert!(!child_memo.is_alive());
        assert!(!child_eff.is_alive());
        assert!(!grand_sig.is_alive());
        assert!(root_sig.is_alive());

        root_sig.set(20);
        assert_eq!(*observed.borrow(), vec![11, 15]);
    });

    assert_eq!(*cleaned.borrow(), vec!["grandchild", "child"]);
}

#[test]
fn scope_run_restores_owner_after_panic_and_rejects_disposed_scope() {
    let rt = ReactiveRuntime::new();

    rt.enter(|| {
        let root = rt.root_scope();
        let child = root.child();

        let panicked = catch_unwind(AssertUnwindSafe(|| {
            child.run(|| {
                assert_eq!(current_scope(), child);
                panic!("boom inside scope.run");
            });
        }));
        assert!(panicked.is_err());
        assert_eq!(current_scope(), root);

        child.dispose();
        let entered_dead = catch_unwind(AssertUnwindSafe(|| {
            child.run(|| {});
        }));
        assert!(entered_dead.is_err());
        assert_eq!(current_scope(), root);
    });
}

#[test]
fn read_signal_unifies_signal_and_memo_with_tracking() {
    let rt = ReactiveRuntime::new();
    let log = Rc::new(RefCell::new(Vec::<(i32, i32)>::new()));

    rt.enter(|| {
        let mut count = create_signal(2_i32);
        let doubled = create_memo(move || count.get() * 2);

        let read_count: ReadSignal<i32> = count.read_only();
        let read_doubled: ReadSignal<i32> = doubled.into();

        assert_eq!(read_count.get_untracked(), 2);
        assert_eq!(read_doubled.try_with(|v| *v + 1), Some(5));
        assert!(read_count.is_alive());
        assert!(read_doubled.is_alive());

        let out = Rc::clone(&log);
        create_effect(move || {
            out.borrow_mut()
                .push((read_count.get(), read_doubled.get()));
        });

        count += 3;
        assert_eq!(*log.borrow(), vec![(2, 4), (5, 10)]);
    });
}

#[test]
fn compound_assign_operators_and_domain_helpers_notify_dependents() {
    let rt = ReactiveRuntime::new();
    let notifications = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let mut num = create_signal(10_i32);
        num += 5;
        assert_eq!(num.get(), 15);
        num -= 3;
        assert_eq!(num.get(), 12);
        num *= 2;
        assert_eq!(num.get(), 24);
        num /= 4;
        assert_eq!(num.get(), 6);
        num %= 4;
        assert_eq!(num.get(), 2);

        let mut bits = create_signal(0b0011_u8);
        bits |= 0b0100;
        bits &= 0b0110;
        bits ^= 0b0010;
        bits <<= 1;
        bits >>= 2;
        assert_eq!(bits.get(), 0b0010);

        let mut flag = create_signal(false);
        flag.toggle();
        assert!(flag.get());

        let mut list = create_signal(Vec::<i32>::new());
        let counter = Rc::clone(&notifications);
        create_effect(move || {
            let _ = list.len();
            *counter.borrow_mut() += 1;
        });
        assert_eq!(*notifications.borrow(), 1);
        // 空列表 pop/clear 不应触发无效通知.
        assert_eq!(list.pop(), None);
        list.clear();
        assert_eq!(*notifications.borrow(), 1);

        list.push(1);
        list.push(2);
        assert_eq!(list.len(), 2);
        assert!(!list.is_empty());
        list.retain(|&x| x > 1);
        assert_eq!(list.pop(), Some(2));
        assert!(list.is_empty());

        let mut opt = create_signal(Some(7_i32));
        assert!(opt.is_some());
        assert_eq!(opt.take(), Some(7));
        assert!(opt.is_none());
        assert_eq!(opt.take(), None);

        let mut text = create_signal(String::from("hi"));
        text += " ";
        text.push_str("opale");
        assert_eq!(text.get(), "hi opale");
        text.clear();
        assert!(text.is_empty());
    });
}

#[test]
fn display_impls_format_and_track_dependencies() {
    let rt = ReactiveRuntime::new();
    let rendered = Rc::new(RefCell::new(Vec::<String>::new()));

    rt.enter(|| {
        let mut count = create_signal(1_usize);
        let doubled = create_memo(move || count.get() * 2);
        let ro = count.read_only();

        let out = Rc::clone(&rendered);
        create_effect(move || {
            out.borrow_mut().push(format!("{count}/{ro}/{doubled}"));
        });

        assert_eq!(*rendered.borrow(), vec!["1/1/2"]);
        count += 2;
        assert_eq!(*rendered.borrow(), vec!["1/1/2", "3/3/6"]);
    });
}

#[test]
fn context_di_walks_ancestors_supports_shadowing_and_drops_on_dispose() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Theme(&'static str);

    struct DropFlag(Rc<RefCell<usize>>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            *self.0.borrow_mut() += 1;
        }
    }

    let rt = ReactiveRuntime::new();
    let drops = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        assert_eq!(use_context::<Theme>(), None);
        provide_context(Theme("dark"));
        assert_eq!(use_context::<Theme>(), Some(Theme("dark")));

        let section = current_scope().child();
        section.run(|| {
            // 未覆盖前继承父级上下文.
            assert_eq!(use_context::<Theme>(), Some(Theme("dark")));

            // 子作用域可遮蔽同类型上下文, 且挂载独立资源随作用域销毁.
            provide_context(Theme("light"));
            provide_context(DropFlag(Rc::clone(&drops)));
            assert_eq!(use_context::<Theme>(), Some(Theme("light")));

            let leaf = current_scope().child();
            leaf.run(|| {
                assert_eq!(use_context::<Theme>(), Some(Theme("light")));
            });
        });

        // 退出并销毁子作用域后, 根作用域上下文不受影响且子上下文值被正确 Drop.
        assert_eq!(use_context::<Theme>(), Some(Theme("dark")));
        section.dispose();
        assert_eq!(*drops.borrow(), 1);
        assert_eq!(section.use_context::<Theme>(), None);
    });
}

#[test]
fn deep_scope_chain_disposes_iteratively_in_lifo_order() {
    let rt = ReactiveRuntime::new();
    let order = Rc::new(RefCell::new(Vec::<usize>::new()));

    rt.enter(|| {
        let top = rt.root_scope().child();
        let mut cursor = top;
        for depth in 0..500_usize {
            let log = Rc::clone(&order);
            cursor.on_cleanup(move || log.borrow_mut().push(depth));
            if depth + 1 < 500 {
                cursor = cursor.child();
            }
        }

        top.dispose();
        assert_eq!(rt.live_scope_count(), 1);
    });

    let recorded = order.borrow();
    assert_eq!(recorded.len(), 500);
    assert_eq!(recorded[0], 499);
    assert_eq!(recorded[499], 0);
}

#[test]
fn try_set_and_try_update_handle_alive_and_disposed_signals_gracefully() {
    let rt = ReactiveRuntime::new();
    let runs = Rc::new(RefCell::new(0_usize));

    rt.enter(|| {
        let child = rt.root_scope().child();
        let mut sig = child.create_signal(10_i32);

        let counter = Rc::clone(&runs);
        child.create_effect(move || {
            let _ = sig.get();
            *counter.borrow_mut() += 1;
        });

        assert!(sig.try_set(20));
        assert_eq!(sig.get(), 20);
        assert_eq!(
            sig.try_update(|v| {
                *v += 5;
                *v
            }),
            Some(25)
        );
        assert_eq!(*runs.borrow(), 3);

        child.dispose();

        assert!(!sig.try_set(99));
        assert_eq!(sig.try_update(|v| *v + 1), None);
        assert_eq!(*runs.borrow(), 3);
    });
}

mod async_tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Wake, Waker};

    use super::*;

    struct CountWaker(AtomicUsize);

    impl CountWaker {
        fn new() -> Arc<Self> {
            Arc::new(Self(AtomicUsize::new(0)))
        }

        fn count(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }

    impl Wake for CountWaker {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn poll_once(fut: &mut SignalChanged, waker: &Arc<CountWaker>) -> Poll<bool> {
        let w: Waker = Arc::clone(waker).into();
        let mut cx = Context::from_waker(&w);
        Pin::new(fut).poll(&mut cx)
    }

    #[test]
    fn signal_changed_wakes_on_write_and_returns_true() {
        let rt = ReactiveRuntime::new();
        let waker = CountWaker::new();

        rt.enter(|| {
            let mut count = create_signal(0_i32);
            assert_eq!(rt.active_signal_waker_count(), 0);

            let mut fut = count.changed();
            assert_eq!(poll_once(&mut fut, &waker), Poll::Pending);
            assert_eq!(rt.active_signal_waker_count(), 1);
            assert_eq!(waker.count(), 0);

            // set_if_changed 同值写入不应误唤醒等待者.
            assert!(!count.set_if_changed(0));
            assert_eq!(waker.count(), 0);

            count.set(1);
            assert_eq!(waker.count(), 1);
            assert_eq!(rt.active_signal_waker_count(), 0);
            assert_eq!(poll_once(&mut fut, &waker), Poll::Ready(true));
        });
    }

    #[test]
    fn signal_changed_resolves_immediately_if_written_before_first_poll() {
        let rt = ReactiveRuntime::new();
        let waker = CountWaker::new();

        rt.enter(|| {
            let mut count = create_signal(1_i32);
            let mut fut = count.changed();
            count.set(2);
            assert_eq!(poll_once(&mut fut, &waker), Poll::Ready(true));
            assert_eq!(rt.active_signal_waker_count(), 0);
        });
    }

    #[test]
    fn signal_changed_wakes_with_false_when_scope_or_runtime_is_disposed() {
        let rt = ReactiveRuntime::new();
        let waker = CountWaker::new();

        rt.enter(|| {
            let child = current_scope().child();
            let sig = child.create_signal(42_i32);
            let mut fut = sig.changed();

            assert_eq!(poll_once(&mut fut, &waker), Poll::Pending);
            assert_eq!(rt.active_signal_waker_count(), 1);

            child.dispose();
            assert_eq!(waker.count(), 1);
            assert_eq!(rt.active_signal_waker_count(), 0);
            assert_eq!(poll_once(&mut fut, &waker), Poll::Ready(false));

            // 对已销毁信号新建 changed() 应直接就绪返回 false.
            let mut already_dead = sig.changed();
            assert_eq!(poll_once(&mut already_dead, &waker), Poll::Ready(false));
        });

        // 整个 ReactiveRuntime 被 drop 后, 外部持有的 SignalChanged 也安全返回 false.
        let rt2 = ReactiveRuntime::new();
        let mut fut2 = rt2.enter(|| create_signal(1_i32).changed());
        assert_eq!(poll_once(&mut fut2, &waker), Poll::Pending);
        drop(rt2);
        assert_eq!(poll_once(&mut fut2, &waker), Poll::Ready(false));
    }

    #[test]
    fn dropping_signal_changed_unregisters_waker_even_outside_runtime_enter() {
        let rt = ReactiveRuntime::new();
        let waker_a = CountWaker::new();
        let waker_b = CountWaker::new();

        let (mut sig, mut fut_a, mut fut_b) = rt.enter(|| {
            let sig = create_signal(0_i32);
            let fut_a = sig.changed();
            let fut_b = sig.changed();
            (sig, fut_a, fut_b)
        });

        assert_eq!(poll_once(&mut fut_a, &waker_a), Poll::Pending);
        assert_eq!(poll_once(&mut fut_b, &waker_b), Poll::Pending);
        assert_eq!(rt.active_signal_waker_count(), 2);

        // 在 ReactiveRuntime::enter 之外 drop fut_a 依然自动清理 waker, 零泄漏.
        drop(fut_a);
        assert_eq!(rt.active_signal_waker_count(), 1);

        rt.enter(|| sig.set(1));
        assert_eq!(waker_a.count(), 0);
        assert_eq!(waker_b.count(), 1);
        assert_eq!(poll_once(&mut fut_b, &waker_b), Poll::Ready(true));
        assert_eq!(rt.active_signal_waker_count(), 0);
    }
}

#[test]
fn effect_and_memo_preserve_owner_scope_on_re_evaluation_from_root_scope() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct ThemeName(&'static str);

    let rt = ReactiveRuntime::new();
    let seen_by_effect = Rc::new(RefCell::new(Vec::<(&'static str, i32)>::new()));
    let cleanup_count = Rc::new(RefCell::new(0_usize));

    let (mut trigger, memo, child_scope) = rt.enter(|| {
        provide_context(ThemeName("root-light"));
        let trigger = create_signal(1_i32);

        let child = current_scope().child();
        let seen = Rc::clone(&seen_by_effect);
        let cleanups = Rc::clone(&cleanup_count);

        let memo = child.run(|| {
            provide_context(ThemeName("child-dark"));

            // 嵌套子 Memo 在另一作用域读取自身的 context, 验栈式恢复互不干扰.
            let inner_scope = current_scope().child();
            let inner_memo = inner_scope.run(|| {
                provide_context(ThemeName("inner-accent"));
                create_memo(move || {
                    let t = use_context::<ThemeName>().expect("inner context");
                    format!("{}:{}", t.0, trigger.get())
                })
            });

            let outer_memo = create_memo(move || {
                let inner_val = inner_memo.get();
                let t = use_context::<ThemeName>().expect("child context");
                format!("{}|{inner_val}", t.0)
            });

            create_effect(move || {
                let v = trigger.get();
                let t = use_context::<ThemeName>().expect("effect child context");
                seen.borrow_mut().push((t.0, v));
                // 重跑期间注册的 on_cleanup 应挂到 child 作用域而非泄漏到 root_scope.
                let c = Rc::clone(&cleanups);
                on_cleanup(move || {
                    *c.borrow_mut() += 1;
                });
            });

            outer_memo
        });

        (trigger, memo, child)
    });

    assert_eq!(
        rt.enter(|| memo.get()),
        "child-dark|inner-accent:1".to_owned()
    );
    assert_eq!(*seen_by_effect.borrow(), vec![("child-dark", 1)]);

    // 从 root_scope (模拟事件回调) 修改信号触发 Memo 与 Effect 重跑: 必须仍命中 child-dark!
    rt.batch(|| trigger.set(2));
    assert_eq!(
        rt.enter(|| memo.get()),
        "child-dark|inner-accent:2".to_owned()
    );
    assert_eq!(
        *seen_by_effect.borrow(),
        vec![("child-dark", 1), ("child-dark", 2)]
    );

    // 销毁 child_scope 后, 两次 Effect 执行中注册的 on_cleanup 应全部被清理 (未泄漏到 root).
    rt.enter(|| child_scope.dispose());
    assert_eq!(*cleanup_count.borrow(), 2);
}

#[test]
fn reactive_handles_implement_hash_debug_and_read_only_collection_helpers() {
    use std::collections::HashSet;

    let rt = ReactiveRuntime::new();
    let debug_str = format!("{rt:?}");
    assert!(debug_str.contains("ReactiveRuntime"));

    rt.enter(|| {
        let mut text = create_signal("hi".to_owned());
        let mut items = create_signal(vec![1_i32, 2]);
        let mut opt = create_signal(Some(10_i32));
        let memo = create_memo(move || text.len());

        // Hash 一致性验证.
        let mut sig_set = HashSet::new();
        sig_set.insert(text);
        assert!(sig_set.contains(&text));

        let mut memo_set = HashSet::new();
        memo_set.insert(memo);
        assert!(memo_set.contains(&memo));

        let mut read_set = HashSet::new();
        read_set.insert(text.read_only());
        assert!(read_set.contains(&ReadSignal::from(text)));

        // Signal<String>::len 与 ReadSignal 只读集合/Option 快捷方法.
        let text_ro = text.read_only();
        let items_ro = items.read_only();
        let opt_ro = opt.read_only();

        assert_eq!(text.len(), 2);
        assert_eq!(text_ro.len(), 2);
        assert!(!text_ro.is_empty());
        assert_eq!(items_ro.len(), 2);
        assert!(!items_ro.is_empty());
        assert!(opt_ro.is_some());
        assert!(!opt_ro.is_none());

        text.clear();
        items.clear();
        let _ = opt.take();

        assert_eq!(text_ro.len(), 0);
        assert!(text_ro.is_empty());
        assert_eq!(items_ro.len(), 0);
        assert!(items_ro.is_empty());
        assert!(!opt_ro.is_some());
        assert!(opt_ro.is_none());
    });
}
