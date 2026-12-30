#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use opale_platform::command::TimerId;
use opale_platform::wake::WakeBackend;
use opale_platform::{HostCommand, WakeHandle};
use opale_reactive::{
    ReactiveRuntime, create_effect, create_signal, current_scope, provide_context,
};

use crate::{
    AsyncRuntime, SignalSender, create_action, create_resource, create_signal_sender, sleep,
    spawn_blocking, spawn_local,
};

struct TestWake {
    count: Arc<AtomicUsize>,
}

impl TestWake {
    fn pair() -> (WakeHandle, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let handle = WakeHandle::new(Self {
            count: Arc::clone(&count),
        });
        (handle, count)
    }
}

impl WakeBackend for TestWake {
    fn wake(&self) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn signal_sender_is_clone_send_and_sync() {
    fn assert_clone_send_sync<T: Clone + Send + Sync>() {}
    assert_clone_send_sync::<SignalSender<String>>();
    assert_clone_send_sync::<SignalSender<Vec<u8>>>();
}

#[test]
fn signal_sender_bridges_worker_thread_writes_wakes_host_and_cleans_up_on_dispose() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let (wake, wake_count) = TestWake::pair();

    let (sig, sender, child) = rt.enter(|| {
        provide_context(async_rt.clone());
        let child = current_scope().child();
        let (sig, sender) = child.run(|| {
            let sig = create_signal(0_u32);
            let sender = create_signal_sender(sig);
            (sig, sender)
        });
        (sig, sender, child)
    });

    // 在 attach_wake 之前发消息: 先安全暂存, attach_wake 时立刻补发一次 wake().
    assert!(sender.send(10));
    assert_eq!(wake_count.load(Ordering::SeqCst), 0);
    async_rt.attach_wake(wake);
    assert_eq!(wake_count.load(Ordering::SeqCst), 1);

    // 后台线程并发推送 set 与 update.
    let worker_tx = sender.clone();
    thread::spawn(move || {
        assert!(worker_tx.update(|v| *v += 5));
        assert!(worker_tx.update(|v| *v *= 2));
    })
    .join()
    .unwrap();

    assert!(wake_count.load(Ordering::SeqCst) >= 3);

    let mut commands = Vec::new();
    let ran = rt.batch(|| async_rt.pump(&mut commands));
    assert!(ran);
    assert_eq!(rt.enter(|| sig.get()), 30);
    assert_eq!(async_rt.active_sender_count(), 1);

    // 销毁子作用域 -> sender 自动失效并释放接收表项.
    rt.enter(|| child.dispose());
    assert!(!sender.is_alive());
    assert!(!sender.send(999));
    assert!(!sender.update(|v| *v = 1));
    assert_eq!(async_rt.active_sender_count(), 0);
}

#[test]
fn spawn_local_awaits_signal_changed_and_cancels_on_scope_dispose() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let log = Rc::new(RefCell::new(Vec::<i32>::new()));

    let (mut trigger, child, handle) = rt.enter(|| {
        provide_context(async_rt.clone());
        let trigger = create_signal(0_i32);
        let child = current_scope().child();
        let out = Rc::clone(&log);

        let handle = child.run(|| {
            spawn_local(async move {
                while trigger.changed().await {
                    out.borrow_mut().push(trigger.get_untracked());
                }
            })
        });
        (trigger, child, handle)
    });

    let mut commands = Vec::new();
    // 首次 pump 进入 changed().await 挂起.
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(async_rt.active_task_count(), 1);
    assert!(log.borrow().is_empty());

    // 两次写入触发异步循环两次推进.
    rt.batch(|| trigger.set(7));
    rt.batch(|| async_rt.pump(&mut commands));
    rt.batch(|| trigger.set(42));
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(*log.borrow(), vec![7, 42]);
    assert!(!handle.is_finished());

    // 销毁子作用域 -> on_cleanup 自动取消任务并清理 Future.
    rt.enter(|| child.dispose());
    assert!(handle.is_cancelled());
    assert_eq!(async_rt.active_task_count(), 0);

    rt.batch(|| trigger.set(100));
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(*log.borrow(), vec![7, 42]);
}

#[test]
fn sleep_emits_schedule_and_cancel_timer_commands_and_resumes_on_fire() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let completed = Rc::new(RefCell::new(Vec::<&'static str>::new()));

    let (handle_fire, handle_cancel) = rt.enter(|| {
        provide_context(async_rt.clone());

        let log1 = Rc::clone(&completed);
        let h1 = spawn_local(async move {
            sleep(Duration::from_millis(250)).await;
            log1.borrow_mut().push("fired");
        });

        let log2 = Rc::clone(&completed);
        let h2 = spawn_local(async move {
            sleep(Duration::from_secs(60)).await;
            log2.borrow_mut().push("should-not-run");
        });

        (h1, h2)
    });

    let mut commands = Vec::new();
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(async_rt.active_timer_count(), 2);

    let scheduled_ids: Vec<TimerId> = commands
        .iter()
        .filter_map(|cmd| match cmd {
            HostCommand::ScheduleTimer { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(scheduled_ids.len(), 2);

    // 取消第二个任务 -> drop Sleep 自动发出 CancelTimer(id2).
    commands.clear();
    rt.enter(|| handle_cancel.cancel());
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(commands.contains(&HostCommand::CancelTimer(scheduled_ids[1])));
    assert_eq!(async_rt.active_timer_count(), 1);

    // 模拟宿主触发第一个定时器 -> 任务完成且不留残留定时器.
    assert!(async_rt.fire_timer(scheduled_ids[0]));
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(handle_fire.is_finished());
    assert_eq!(*completed.borrow(), vec!["fired"]);
    assert_eq!(async_rt.active_timer_count(), 0);
    assert_eq!(async_rt.active_task_count(), 0);
}

#[test]
fn spawn_blocking_offloads_work_wakes_ui_and_handles_worker_panic() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let (wake, wake_count) = TestWake::pair();
    async_rt.attach_wake(wake);

    let (result_sig, panic_sig, handle) = rt.enter(|| {
        provide_context(async_rt.clone());
        let mut result_sig = create_signal(0_i32);
        let mut panic_sig = create_signal(Some(1_i32));

        let handle = spawn_local(async move {
            if let Some(val) = spawn_blocking(|| 21 * 2).await {
                result_sig.set(val);
            }
            let panicked: Option<i32> = spawn_blocking(|| panic!("expected test panic")).await;
            panic_sig.set(panicked);
        });
        (result_sig, panic_sig, handle)
    });

    let mut commands = Vec::new();
    for _ in 0..100 {
        rt.batch(|| async_rt.pump(&mut commands));
        if handle.is_finished() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }

    assert!(handle.is_finished());
    assert!(wake_count.load(Ordering::SeqCst) >= 2);
    assert_eq!(rt.enter(|| result_sig.get()), 42);
    assert_eq!(rt.enter(|| panic_sig.get()), None);
}

#[test]
fn nested_spawn_local_inherits_parent_scope_and_disposes_together() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let inner_handle: Rc<RefCell<Option<crate::TaskHandle>>> = Rc::new(RefCell::new(None));

    let (child, observed_effect_runs) = rt.enter(|| {
        provide_context(async_rt.clone());
        let child = current_scope().child();
        let runs = Rc::new(RefCell::new(0_usize));
        let slot = Rc::clone(&inner_handle);

        child.run(|| {
            let mut sig = create_signal(0_i32);
            let r = Rc::clone(&runs);
            create_effect(move || {
                let _ = sig.get();
                *r.borrow_mut() += 1;
            });

            spawn_local(async move {
                // 在异步任务内部再 spawn_local 应继承 child 作用域, 而非泄漏到 root_scope.
                let nested = spawn_local(async move {
                    sleep(Duration::from_secs(30)).await;
                    sig.try_set(99);
                });
                *slot.borrow_mut() = Some(nested);
            });
        });

        (child, runs)
    });

    let mut commands = Vec::new();
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(async_rt.active_task_count(), 1);
    assert_eq!(async_rt.active_timer_count(), 1);

    rt.enter(|| child.dispose());
    assert!(
        inner_handle
            .borrow()
            .as_ref()
            .expect("nested task spawned")
            .is_cancelled()
    );
    assert_eq!(async_rt.active_task_count(), 0);
    assert_eq!(async_rt.active_timer_count(), 0);
    assert_eq!(*observed_effect_runs.borrow(), 1);
}

fn collect_scheduled_timers(commands: &[HostCommand]) -> Vec<TimerId> {
    commands
        .iter()
        .filter_map(|cmd| match cmd {
            HostCommand::ScheduleTimer { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

#[test]
fn resource_fetches_on_mount_cancels_stale_source_and_deduplicates_equal_source() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let fetch_calls = Rc::new(RefCell::new(Vec::<u32>::new()));

    let (mut query, res) = rt.enter(|| {
        provide_context(async_rt.clone());
        let query = create_signal(1_u32);
        let log = Rc::clone(&fetch_calls);
        let res = create_resource(
            move || query.get(),
            move |id| {
                log.borrow_mut().push(id);
                async move {
                    sleep(Duration::from_millis(100)).await;
                    format!("item-{id}")
                }
            },
        );
        (query, res)
    });

    // 挂载立即进入加载态, 尚未有数据.
    assert!(rt.enter(|| res.is_loading()));
    assert_eq!(rt.enter(|| res.get()), None);
    assert_eq!(*fetch_calls.borrow(), vec![1]);

    let mut commands = Vec::new();
    rt.batch(|| async_rt.pump(&mut commands));
    let timers_1 = collect_scheduled_timers(&commands);
    assert_eq!(timers_1.len(), 1);

    // 写入相同值 (1 -> 1): source 去重, 不触发冗余请求.
    commands.clear();
    rt.batch(|| query.set(1));
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(*fetch_calls.borrow(), vec![1]);
    assert!(commands.is_empty());

    // 切换到新 source (1 -> 2): 取消旧任务并发出 CancelTimer(t1).
    commands.clear();
    rt.batch(|| query.set(2));
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(*fetch_calls.borrow(), vec![1, 2]);
    assert!(commands.contains(&HostCommand::CancelTimer(timers_1[0])));
    let timers_2 = collect_scheduled_timers(&commands);
    assert_eq!(timers_2.len(), 1);

    // 即使旧定时器迟到触发也不会覆盖新结果; 新定时器完成才写入 value 并清除 loading.
    assert!(!async_rt.fire_timer(timers_1[0]));
    assert!(async_rt.fire_timer(timers_2[0]));
    commands.clear();
    rt.batch(|| async_rt.pump(&mut commands));

    assert!(!rt.enter(|| res.is_loading()));
    assert_eq!(rt.enter(|| res.get()), Some("item-2".to_owned()));
}

#[test]
fn resource_stale_while_revalidate_isolates_value_subscribers_and_supports_clear_and_dispose() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let counter = Rc::new(RefCell::new(0_u32));
    let value_effect_runs = Rc::new(RefCell::new(0_usize));
    let loading_effect_runs = Rc::new(RefCell::new(0_usize));

    let (child, res) = rt.enter(|| {
        provide_context(async_rt.clone());
        let child = current_scope().child();
        let c = Rc::clone(&counter);
        let vr = Rc::clone(&value_effect_runs);
        let lr = Rc::clone(&loading_effect_runs);

        let res = child.run(|| {
            let res = create_resource(
                || (),
                move |()| {
                    let mut n = c.borrow_mut();
                    *n += 1;
                    let version = *n;
                    async move {
                        sleep(Duration::from_millis(50)).await;
                        version
                    }
                },
            );

            let val_sig = res.value();
            create_effect(move || {
                let _ = val_sig.get();
                *vr.borrow_mut() += 1;
            });

            let load_sig = res.loading();
            create_effect(move || {
                let _ = load_sig.get();
                *lr.borrow_mut() += 1;
            });

            res
        });

        (child, res)
    });

    // 首次挂载: 两个 effect 各跑 1 次.
    assert_eq!(*value_effect_runs.borrow(), 1);
    assert_eq!(*loading_effect_runs.borrow(), 1);

    let mut commands = Vec::new();
    rt.batch(|| async_rt.pump(&mut commands));
    let t1 = collect_scheduled_timers(&commands)[0];
    assert!(async_rt.fire_timer(t1));
    commands.clear();
    rt.batch(|| async_rt.pump(&mut commands));

    assert_eq!(rt.enter(|| res.get()), Some(1));
    assert!(!rt.enter(|| res.is_loading()));
    assert_eq!(*value_effect_runs.borrow(), 2);
    assert_eq!(*loading_effect_runs.borrow(), 2);

    // 调用 reload(): 保留旧值 Some(1), 只唤醒 loading 订阅方, 绝不唤醒 value 订阅方!
    commands.clear();
    rt.batch(|| res.reload());
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(rt.enter(|| res.get()), Some(1));
    assert!(rt.enter(|| res.is_loading()));
    assert_eq!(*value_effect_runs.borrow(), 2);
    assert_eq!(*loading_effect_runs.borrow(), 3);

    // 第 2 轮完成 -> 同时更新 value=Some(2) 和 loading=false.
    let t2 = collect_scheduled_timers(&commands)[0];
    assert!(async_rt.fire_timer(t2));
    commands.clear();
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(rt.enter(|| res.get()), Some(2));
    assert!(!rt.enter(|| res.is_loading()));
    assert_eq!(*value_effect_runs.borrow(), 3);
    assert_eq!(*loading_effect_runs.borrow(), 4);

    // reload_clear(): 清空缓存并重新拉取; 接着 cancel() 应立刻取消并置 loading=false.
    commands.clear();
    rt.batch(|| res.reload_clear());
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(rt.enter(|| res.get()), None);
    assert!(rt.enter(|| res.is_loading()));
    assert_eq!(async_rt.active_task_count(), 1);

    commands.clear();
    rt.batch(|| res.cancel());
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(!rt.enter(|| res.is_loading()));
    assert_eq!(async_rt.active_task_count(), 0);

    // 再次 reload 后销毁作用域: 在途任务自动取消, 后续 reload 为安全空操作.
    commands.clear();
    rt.batch(|| res.reload());
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(async_rt.active_task_count(), 1);

    rt.enter(|| child.dispose());
    assert_eq!(async_rt.active_task_count(), 0);
    assert_eq!(async_rt.active_timer_count(), 0);
    rt.enter(|| {
        res.reload();
        res.clear();
        res.cancel();
    });
    assert_eq!(async_rt.active_task_count(), 0);
}

#[test]
fn action_runs_only_on_dispatch_cancels_previous_and_cleans_up_on_dispose() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();
    let value_effect_runs = Rc::new(RefCell::new(0_usize));

    let (child, action) = rt.enter(|| {
        provide_context(async_rt.clone());
        let child = current_scope().child();
        let vr = Rc::clone(&value_effect_runs);

        let action = child.run(|| {
            let action = create_action(|input: &'static str| async move {
                sleep(Duration::from_millis(80)).await;
                format!("done:{input}")
            });
            let val_sig = action.value();
            create_effect(move || {
                let _ = val_sig.get();
                *vr.borrow_mut() += 1;
            });
            action
        });

        (child, action)
    });

    // 挂载时不自动执行.
    let mut commands = Vec::new();
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(!rt.enter(|| action.is_pending()));
    assert_eq!(rt.enter(|| action.get()), None);
    assert_eq!(async_rt.active_task_count(), 0);
    assert_eq!(*value_effect_runs.borrow(), 1);

    // 从根作用域 (模拟 on_click) 触发 dispatch: pending 变 true, value 订阅方不被唤醒.
    rt.batch(|| action.dispatch("first"));
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(rt.enter(|| action.is_pending()));
    assert_eq!(*value_effect_runs.borrow(), 1);
    let t1 = collect_scheduled_timers(&commands)[0];

    // 在途期间再次 dispatch: 最新优先, 取消第一次并启动第二次.
    commands.clear();
    rt.batch(|| action.dispatch("second"));
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(commands.contains(&HostCommand::CancelTimer(t1)));
    let t2 = collect_scheduled_timers(&commands)[0];

    // 第二次完成 -> 写入 Some("done:second") 且 pending 复位为 false.
    assert!(async_rt.fire_timer(t2));
    commands.clear();
    rt.batch(|| async_rt.pump(&mut commands));
    assert!(!rt.enter(|| action.is_pending()));
    assert_eq!(rt.enter(|| action.get()), Some("done:second".to_owned()));
    assert_eq!(*value_effect_runs.borrow(), 2);

    // clear() 清空结果.
    rt.batch(|| action.clear());
    assert_eq!(rt.enter(|| action.get()), None);

    // 在途时销毁 child 作用域: 自动取消且后续 dispatch 为空操作.
    commands.clear();
    rt.batch(|| action.dispatch("third"));
    rt.batch(|| async_rt.pump(&mut commands));
    assert_eq!(async_rt.active_task_count(), 1);

    rt.enter(|| child.dispose());
    assert_eq!(async_rt.active_task_count(), 0);
    assert_eq!(async_rt.active_timer_count(), 0);

    rt.batch(|| action.dispatch("after-dispose"));
    assert_eq!(async_rt.active_task_count(), 0);
}

#[test]
fn task_handle_implements_eq_scoped_to_runtime() {
    let rt_a = ReactiveRuntime::new();
    let async_a = AsyncRuntime::new();
    let rt_b = ReactiveRuntime::new();
    let async_b = AsyncRuntime::new();

    let (h1, h2) = rt_a.enter(|| {
        provide_context(async_a.clone());
        let h1 = spawn_local(async {});
        let h2 = spawn_local(async {});
        (h1, h2)
    });
    let h_other_rt = rt_b.enter(|| {
        provide_context(async_b.clone());
        spawn_local(async {})
    });

    assert_eq!(h1, h1.clone());
    assert_ne!(h1, h2);
    // 不同 AsyncRuntime 下即使 TaskId 都是 1 也不应相等.
    assert_ne!(h1, h_other_rt);
}

#[test]
fn action_dispatch_reentrant_cancel_from_pending_effect_does_not_leak_task() {
    let rt = ReactiveRuntime::new();
    let async_rt = AsyncRuntime::new();

    let action = rt.enter(|| {
        provide_context(async_rt.clone());
        let action = create_action(|_: ()| async move {
            sleep(Duration::from_millis(50)).await;
            42_u32
        });
        let action_for_effect = action.clone();
        create_effect(move || {
            if action_for_effect.is_pending() {
                action_for_effect.cancel();
            }
        });
        action
    });

    // 非 batch 场景下直接触发 dispatch: pending 置 true 立即同步唤醒上面的取消 Effect,
    // 必须干净取消刚注册的任务而不留悬空 active_task.
    rt.enter(|| action.dispatch(()));
    assert!(!rt.enter(|| action.is_pending()));
    assert_eq!(async_rt.active_task_count(), 0);
}
