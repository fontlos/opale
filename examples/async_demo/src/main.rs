//! Async dashboard example demonstrating `create_resource` (Stale-While-Revalidate +
//! reactive source cancellation), periodic `spawn_local` + `sleep` auto-refresh,
//! `create_action` backed by `spawn_blocking`, `Theme`, and real `.disabled(...)`.

use std::cell::Cell;
use std::time::Duration;

use opale::prelude::*;
use opale::style::{BoxShadow, CursorIcon, Theme, ThemeMode, use_theme};
use opale::task::{
    Action, Resource, create_action, create_resource, sleep, spawn_blocking, spawn_local,
};

const AUTO_REFRESH_SECS: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Region {
    UsEast,
    EuWest,
    ApTokyo,
}

impl Region {
    const fn label(self) -> &'static str {
        match self {
            Self::UsEast => "US-East",
            Self::EuWest => "EU-West",
            Self::ApTokyo => "AP-Tokyo",
        }
    }

    const fn base_latency_ms(self) -> u32 {
        match self {
            Self::UsEast => 18,
            Self::EuWest => 34,
            Self::ApTokyo => 52,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServiceMetric {
    name: &'static str,
    latency_ms: u32,
    load_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RegionSnapshot {
    region: Region,
    revision: u32,
    services: [ServiceMetric; 3],
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_theme_mode(ThemeMode::System)
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / async_demo")
                .with_size(900.0, 660.0),
        )
        .run(async_dashboard)
}

fn async_dashboard() -> impl View {
    let theme = use_theme();
    let region = create_signal(Region::UsEast);
    let revision_counter = Cell::new(0_u32);
    let auto_refresh = create_signal(true);
    let mut countdown = create_signal(AUTO_REFRESH_SECS);

    // 1. 响应式数据拉取 (Query): region 切换自动取消旧请求, reload() 保留旧数据无白屏刷新.
    let metrics = create_resource(
        move || region.get(),
        move |target_region| {
            let rev = revision_counter.get().wrapping_add(1);
            revision_counter.set(rev);
            async move {
                // 模拟异步网络延迟 (零 OS 线程宿主定时器).
                sleep(Duration::from_millis(550)).await;
                let base = target_region.base_latency_ms();
                let jitter = (rev * 7) % 13;
                RegionSnapshot {
                    region: target_region,
                    revision: rev,
                    services: [
                        ServiceMetric {
                            name: "API Gateway",
                            latency_ms: base + jitter,
                            load_pct: 28 + (rev * 5) % 41,
                        },
                        ServiceMetric {
                            name: "Auth Service",
                            latency_ms: base + 9 + (jitter / 2),
                            load_pct: 19 + (rev * 7) % 35,
                        },
                        ServiceMetric {
                            name: "Metrics DB",
                            latency_ms: base + 22 + jitter,
                            load_pct: 42 + (rev * 11) % 38,
                        },
                    ],
                }
            }
        },
    );

    // 2. 定时自动刷新协程: 每秒推进倒计时, 归零时触发 Stale-While-Revalidate reload().
    let refresh_metrics = metrics.clone();
    spawn_local(async move {
        loop {
            sleep(Duration::from_secs(1)).await;
            if !auto_refresh.get_untracked() {
                continue;
            }
            let remaining = countdown.get_untracked();
            if remaining <= 1 {
                countdown.set(AUTO_REFRESH_SECS);
                refresh_metrics.reload();
            } else {
                countdown.set(remaining - 1);
            }
        }
    });

    // 3. 主动操作 (Mutation): 挂载时不执行, 点击时在后台线程运行模拟健康探测.
    let ping_action = create_action(|target_region: Region| async move {
        sleep(Duration::from_millis(300)).await;
        let checksum = spawn_blocking(move || {
            // 模拟后台同步计算/诊断任务.
            let seed = u64::from(target_region.base_latency_ms());
            (1..=4_000_u64).fold(seed, |acc, i| acc.wrapping_mul(31).wrapping_add(i)) % 97
        })
        .await
        .unwrap_or(0);
        format!(
            "{} healthy (rtt {} ms, probe #{checksum})",
            target_region.label(),
            target_region.base_latency_ms() + (checksum as u32 % 9)
        )
    });

    let card = column()
        .gap(18.0)
        .stretch()
        .width(580.0)
        .padding(28.0)
        .background(move || theme.with(|t| t.colors.surface))
        .rounded(24.0)
        .border(1.0, move || theme.with(|t| t.colors.border))
        .shadow(move || theme.with(|t| BoxShadow::drop(0.0, 22.0, 44.0, t.colors.shadow)))
        .child(header(theme, metrics.loading(), auto_refresh, countdown))
        .child(region_toolbar(theme, region, metrics.clone(), countdown))
        .child(metrics_table(theme, metrics.value()))
        .child(action_footer(
            theme,
            region,
            ping_action,
            auto_refresh,
            countdown,
        ));

    container()
        .background(move || theme.with(|t| t.colors.backdrop))
        .align_center()
        .child(card)
}

fn header(
    theme: ReadSignal<Theme>,
    loading: ReadSignal<bool>,
    auto_refresh: Signal<bool>,
    countdown: Signal<u64>,
) -> impl View {
    let auto_read = auto_refresh.read_only();
    let cd_read = countdown.read_only();

    row()
        .min_height(26.0)
        .gap(10.0)
        .align_center()
        .child(rect().size(10.0, 10.0).rounded(5.0).background(move || {
            theme.with(|t| {
                if loading.get() {
                    t.colors.warning
                } else {
                    t.colors.success
                }
            })
        }))
        .child(
            label("OPALE ASYNC DASHBOARD")
                .font_size(12.0)
                .semibold()
                .letter_spacing(1.1)
                .color(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(spacer())
        .child(
            label(move || {
                if loading.get() {
                    "Refreshing...".to_owned()
                } else if auto_read.get() {
                    format!("Auto-refresh in {}s", cd_read.get())
                } else {
                    "Auto-refresh paused".to_owned()
                }
            })
            .font_size(12.0)
            .medium()
            .color(move || {
                theme.with(|t| {
                    if loading.get() {
                        t.colors.warning
                    } else {
                        t.colors.text_muted
                    }
                })
            }),
        )
}

fn region_toolbar(
    theme: ReadSignal<Theme>,
    mut region: Signal<Region>,
    metrics: Resource<RegionSnapshot>,
    mut countdown: Signal<u64>,
) -> impl View {
    let region_read = region.read_only();
    let loading = metrics.loading();

    let region_btn = move |target: Region| {
        let mut hovered = create_signal(false);
        container()
            .height(34.0)
            .padding((12.0, 0.0))
            .rounded(10.0)
            .border(1.0, move || theme.with(|t| t.colors.border_strong))
            .align_center()
            .cursor(CursorIcon::Pointer)
            .background(move || {
                theme.with(|t| {
                    if region_read.get() == target {
                        t.colors.primary
                    } else if hovered.get() {
                        t.colors.surface_hover
                    } else {
                        t.colors.surface_elevated
                    }
                })
            })
            .on_hover(move |h| hovered.set(h))
            .on_click(move || {
                region.set(target);
                countdown.set(AUTO_REFRESH_SECS);
            })
            .child(
                label(target.label())
                    .font_size(13.0)
                    .semibold()
                    .color(move || {
                        theme.with(|t| {
                            if region_read.get() == target {
                                t.colors.on_primary
                            } else {
                                t.colors.text
                            }
                        })
                    }),
            )
    };

    let reload_handle = metrics.clone();
    let clear_handle = metrics;

    row()
        .gap(8.0)
        .align_center()
        .child(region_btn(Region::UsEast))
        .child(region_btn(Region::EuWest))
        .child(region_btn(Region::ApTokyo))
        .child(spacer())
        .child(
            button(label("Refresh").font_size(13.0).semibold())
                .primary()
                .height(34.0)
                .padding((12.0, 0.0))
                .rounded(10.0)
                .aria_label("Manual refresh")
                .on_click(move || {
                    countdown.set(AUTO_REFRESH_SECS);
                    reload_handle.reload();
                })
                .disabled(loading),
        )
        .child(
            button(label("Clear").font_size(13.0).medium())
                .height(34.0)
                .padding((10.0, 0.0))
                .rounded(10.0)
                .aria_label("Clear cache and reload")
                .on_click(move || {
                    countdown.set(AUTO_REFRESH_SECS);
                    clear_handle.reload_clear();
                }),
        )
}

fn metrics_table(
    theme: ReadSignal<Theme>,
    snapshot: ReadSignal<Option<RegionSnapshot>>,
) -> impl View {
    // 细粒度订阅 snapshot: reload() 期间不清空旧值, 表格零白屏闪烁.
    show(
        move || snapshot.is_none(),
        move || {
            container()
                .fill_width()
                .min_height(192.0)
                .rounded(16.0)
                .background(move || theme.with(|t| t.colors.backdrop))
                .border(1.0, move || theme.with(|t| t.colors.border))
                .align_center()
                .child(
                    label("Fetching region metrics...")
                        .font_size(14.0)
                        .color(move || theme.with(|t| t.colors.text_muted)),
                )
        },
    )
    .fallback(move || {
        column()
            .gap(10.0)
            .stretch()
            .min_height(192.0)
            .child(
                row()
                    .padding((6.0, 0.0))
                    .align_center()
                    .child(
                        label(move || {
                            snapshot.with(|opt| match opt {
                                Some(s) => {
                                    format!("{}  |  Snapshot #{}", s.region.label(), s.revision)
                                }
                                None => String::new(),
                            })
                        })
                        .font_size(12.0)
                        .semibold()
                        .color(move || theme.with(|t| t.colors.primary)),
                    )
                    .child(spacer())
                    .child(
                        label("Stale-While-Revalidate")
                            .font_size(11.0)
                            .color(move || theme.with(|t| t.colors.text_muted)),
                    ),
            )
            .child(metric_row(theme, snapshot, 0))
            .child(metric_row(theme, snapshot, 1))
            .child(metric_row(theme, snapshot, 2))
    })
}

fn metric_row(
    theme: ReadSignal<Theme>,
    snapshot: ReadSignal<Option<RegionSnapshot>>,
    index: usize,
) -> impl View {
    row()
        .gap(12.0)
        .align_center()
        .min_height(46.0)
        .padding((16.0, 8.0))
        .rounded(12.0)
        .background(move || theme.with(|t| t.colors.backdrop))
        .border(1.0, move || theme.with(|t| t.colors.border))
        .child(
            label(move || {
                snapshot.with(|opt| {
                    opt.as_ref()
                        .map_or(String::new(), |s| s.services[index].name.to_owned())
                })
            })
            .font_size(14.0)
            .semibold()
            .expanded(1.0),
        )
        .child(
            label(move || {
                snapshot.with(|opt| {
                    opt.as_ref().map_or(String::new(), |s| {
                        format!("{} ms", s.services[index].latency_ms)
                    })
                })
            })
            .font_size(13.0)
            .medium()
            .color(move || theme.with(|t| t.colors.success)),
        )
        .child(
            label(move || {
                snapshot.with(|opt| {
                    opt.as_ref().map_or(String::new(), |s| {
                        format!("CPU {}%", s.services[index].load_pct)
                    })
                })
            })
            .font_size(13.0)
            .color(move || theme.with(|t| t.colors.text_muted)),
        )
}

fn action_footer(
    theme: ReadSignal<Theme>,
    region: Signal<Region>,
    ping_action: Action<Region, String>,
    mut auto_refresh: Signal<bool>,
    mut countdown: Signal<u64>,
) -> impl View {
    let pending = ping_action.pending();
    let result = ping_action.value();
    let auto_read = auto_refresh.read_only();

    column()
        .gap(10.0)
        .stretch()
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    button(
                        label(move || {
                            if pending.get() {
                                "Pinging...".to_owned()
                            } else {
                                "Run Health Ping".to_owned()
                            }
                        })
                        .font_size(13.0)
                        .semibold(),
                    )
                    .primary()
                    .height(36.0)
                    .padding((14.0, 0.0))
                    .rounded(10.0)
                    .aria_label("Run async health ping")
                    .on_click(move || {
                        ping_action.dispatch(region.get_untracked());
                    })
                    .disabled(pending),
                )
                .child(
                    button(
                        label(move || {
                            if auto_read.get() {
                                "Pause Auto".to_owned()
                            } else {
                                "Resume Auto".to_owned()
                            }
                        })
                        .font_size(13.0)
                        .medium(),
                    )
                    .height(36.0)
                    .padding((12.0, 0.0))
                    .rounded(10.0)
                    .aria_label("Toggle auto refresh")
                    .on_click(move || {
                        auto_refresh.update(|on| *on = !*on);
                        countdown.set(AUTO_REFRESH_SECS);
                    }),
                )
                .child(spacer()),
        )
        .child(
            container()
                .fill_width()
                .min_height(38.0)
                .padding((14.0, 8.0))
                .rounded(10.0)
                .background(move || theme.with(|t| t.colors.backdrop))
                .border(1.0, move || theme.with(|t| t.colors.border))
                .child(
                    label(move || {
                        result.with(|opt| match opt {
                            Some(msg) => msg.clone(),
                            None => {
                                "Click 'Run Health Ping' to execute an on-demand Action.".to_owned()
                            }
                        })
                    })
                    .font_size(12.0)
                    .color(move || theme.with(|t| t.colors.text_muted)),
                ),
        )
}
