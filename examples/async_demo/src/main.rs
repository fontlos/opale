//! Async dashboard example demonstrating `create_resource` (Stale-While-Revalidate +
//! reactive source cancellation), periodic `spawn_local` + `sleep` auto-refresh, and
//! `create_action` backed by `spawn_blocking`.

use std::cell::Cell;
use std::time::Duration;

use opale::color::hex;
use opale::prelude::*;
use opale::style::{BoxShadow, CursorIcon};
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
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / async_demo")
                .with_size(900.0, 660.0),
        )
        .run(async_dashboard)
}

fn async_dashboard() -> impl View {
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

    let backdrop = hex(0x181825);
    let card_bg = hex(0x1e1e2e);
    let card_border = hex(0x313244);

    let card = column()
        .gap(18.0)
        .stretch()
        .width(580.0)
        .padding(28.0)
        .background(card_bg)
        .rounded(24.0)
        .border(1.0, card_border)
        .shadow(BoxShadow::drop(0.0, 22.0, 44.0, rgba(0, 0, 0, 0.57)))
        .child(header(metrics.loading(), auto_refresh, countdown))
        .child(region_toolbar(region, metrics.clone(), countdown))
        .child(metrics_table(metrics.value()))
        .child(action_footer(region, ping_action, auto_refresh, countdown));

    container().background(backdrop).align_center().child(card)
}

fn header(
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
            if loading.get() {
                hex(0xf9e2af)
            } else {
                hex(0xa6e3a1)
            }
        }))
        .child(
            label("OPALE ASYNC DASHBOARD")
                .font_size(12.0)
                .semibold()
                .letter_spacing(1.1)
                .color(hex(0xa6adc8)),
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
                if loading.get() {
                    hex(0xf9e2af)
                } else {
                    hex(0x7f849c)
                }
            }),
        )
}

fn region_toolbar(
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
            .border(1.0, hex(0x45475a))
            .align_center()
            .cursor(CursorIcon::Pointer)
            .background(move || {
                if region_read.get() == target {
                    hex(0x89b4fa)
                } else if hovered.get() {
                    hex(0x36384d)
                } else {
                    hex(0x2a2b3c)
                }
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
                        if region_read.get() == target {
                            hex(0x11111b)
                        } else {
                            hex(0xcdd6f4)
                        }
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
            button(
                label("Refresh")
                    .font_size(13.0)
                    .semibold()
                    .color(hex(0x11111b)),
            )
            .height(34.0)
            .padding((12.0, 0.0))
            .rounded(10.0)
            .colors(hex(0x89b4fa), hex(0xa6c8ff), hex(0x74a0ec))
            .aria_label("Manual refresh")
            .on_click(move || {
                countdown.set(AUTO_REFRESH_SECS);
                reload_handle.reload();
            })
            .opacity(move || if loading.get() { 0.6 } else { 1.0 }),
        )
        .child(
            button(label("Clear").font_size(13.0).medium().color(hex(0xcdd6f4)))
                .height(34.0)
                .padding((10.0, 0.0))
                .rounded(10.0)
                .border(1.0, hex(0x45475a))
                .colors(hex(0x2a2b3c), hex(0x36384d), hex(0x45475a))
                .aria_label("Clear cache and reload")
                .on_click(move || {
                    countdown.set(AUTO_REFRESH_SECS);
                    clear_handle.reload_clear();
                }),
        )
}

fn metrics_table(snapshot: ReadSignal<Option<RegionSnapshot>>) -> impl View {
    // 细粒度订阅 snapshot: reload() 期间不清空旧值, 表格零白屏闪烁.
    show(
        move || snapshot.with(Option::is_none),
        move || {
            container()
                .fill_width()
                .min_height(192.0)
                .rounded(16.0)
                .background(hex(0x181825))
                .border(1.0, hex(0x313244))
                .align_center()
                .child(
                    label("Fetching region metrics...")
                        .font_size(14.0)
                        .color(hex(0x7f849c)),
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
                        .color(hex(0x89b4fa)),
                    )
                    .child(spacer())
                    .child(
                        label("Stale-While-Revalidate")
                            .font_size(11.0)
                            .color(hex(0x6c7086)),
                    ),
            )
            .child(metric_row(snapshot, 0))
            .child(metric_row(snapshot, 1))
            .child(metric_row(snapshot, 2))
    })
}

fn metric_row(snapshot: ReadSignal<Option<RegionSnapshot>>, index: usize) -> impl View {
    row()
        .gap(12.0)
        .align_center()
        .min_height(46.0)
        .padding((16.0, 8.0))
        .rounded(12.0)
        .background(hex(0x181825))
        .border(1.0, hex(0x313244))
        .child(
            label(move || {
                snapshot.with(|opt| {
                    opt.as_ref()
                        .map_or(String::new(), |s| s.services[index].name.to_owned())
                })
            })
            .font_size(14.0)
            .semibold()
            .color(hex(0xcdd6f4))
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
            .color(hex(0xa6e3a1)),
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
            .color(hex(0xa6adc8)),
        )
}

fn action_footer(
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
                        .semibold()
                        .color(hex(0x11111b)),
                    )
                    .height(36.0)
                    .padding((14.0, 0.0))
                    .rounded(10.0)
                    .colors(hex(0xa6e3a1), hex(0xbef2b9), hex(0x8bd486))
                    .aria_label("Run async health ping")
                    .on_click(move || {
                        ping_action.dispatch(region.get_untracked());
                    })
                    .opacity(move || if pending.get() { 0.65 } else { 1.0 }),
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
                        .medium()
                        .color(hex(0xcdd6f4)),
                    )
                    .height(36.0)
                    .padding((12.0, 0.0))
                    .rounded(10.0)
                    .border(1.0, hex(0x45475a))
                    .colors(hex(0x2a2b3c), hex(0x36384d), hex(0x45475a))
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
                .background(hex(0x181825))
                .border(1.0, hex(0x313244))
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
                    .color(hex(0xa6adc8)),
                ),
        )
}
