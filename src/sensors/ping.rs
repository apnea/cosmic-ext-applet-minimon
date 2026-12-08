//! Round-trip time to a host, measured with ICMP echo requests, and the
//! jitter of the recent replies.

use std::any::Any;
use std::collections::VecDeque;
use std::io;
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bounded_vec_deque::BoundedVecDeque;
use cosmic::Element;
use cosmic::widget::settings;
use log::{error, info, warn};
use socket2::{Domain, Protocol, Socket, Type};
use sysinfo::Networks;

use crate::{
    app::Message,
    colorpicker::DemoGraph,
    config::{
        ChartColors, ChartKind, ColorVariant, DeviceKind, PING_WINDOW_RANGE, PingConfig, ThemeMode,
    },
    fl,
    svg_graph::SvgColors,
};

use crate::ui;

use super::Sensor;

/// Probes kept for the chart; the panel draws the newest [`GRAPH_SAMPLES`].
const MAX_SAMPLES: usize = 30;
const GRAPH_SAMPLES: usize = 21;
/// Time between the starts of two probes.
const PROBE_INTERVAL: Duration = Duration::from_secs(1);
/// How long a reply may take before the request counts as lost.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
/// Shown where there is no reading.
const NO_VALUE: &str = "—";
/// Names the jitter as the spread around the latency.
const JITTER_PREFIX: &str = "±";
const ECHO_REPLY: u8 = 0;
const ECHO_REQUEST: u8 = 8;
/// Body of every request, recognising its reply.
const PAYLOAD: &[u8] = b"minimon";
/// Eight header bytes, then the payload.
const PACKET_LEN: usize = 15;
const REPLY_BUFFER_SIZE: usize = 1504;

static COLOR_CHOICES: LazyLock<[(&'static str, ColorVariant); 4]> = LazyLock::new(|| {
    [
        (fl!("graph-ping-latency").leak(), ColorVariant::Graph1),
        (fl!("graph-ping-jitter").leak(), ColorVariant::Graph2),
        (fl!("graph-line-back").leak(), ColorVariant::Background),
        (fl!("graph-line-frame").leak(), ColorVariant::Frame),
    ]
});

/// What one probe found.
#[derive(Debug, Clone, PartialEq)]
struct Sample {
    /// Round-trip time in milliseconds, `None` for a lost request.
    rtt: Option<f64>,
    /// The interface the request went through, when it could be told.
    via: Option<String>,
}

/// What the worker reads before each probe.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Target {
    /// Name or IPv4 address to send echo requests to.
    host: String,
    /// The interface to send from: `None` follows the default route.
    interface: Option<String>,
}

impl Target {
    fn new(config: &PingConfig) -> Self {
        Self {
            host: config.host.clone(),
            interface: config.interface.clone(),
        }
    }
}

/// How echo requests are sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    /// Written to an unprivileged ICMP socket.
    Icmp,
    /// The system `ping`, run once per probe.
    Command,
}

#[derive(Debug)]
pub struct Ping {
    /// Round-trip time of each probe in milliseconds, a lost one stored as 0.
    latency: BoundedVecDeque<f64>,
    /// Jitter after each probe.
    jitter: BoundedVecDeque<f64>,
    /// The replies the jitter is computed over.
    replies: BoundedVecDeque<f64>,
    /// Round-trip time of the newest probe, `None` while the newest one is lost.
    latest: Option<f64>,
    /// The interface the newest probe went through.
    via: Option<String>,
    /// What to probe, read before each probe so that edits apply at once.
    target: Arc<Mutex<Target>>,
    /// Probe results not yet added to the series.
    results: Option<Receiver<Sample>>,
    worker: Worker,
    svg_colors: SvgColors,
    graph_options: Vec<super::GraphOption>,
    config: PingConfig,
}

/// A probe thread. It is never joined: it notices the stop flag within one
/// probe and exits on its own, so stopping it never waits.
#[derive(Debug, Default)]
struct Worker {
    stop: Option<Arc<AtomicBool>>,
}

impl Worker {
    fn is_running(&self) -> bool {
        self.stop.is_some()
    }

    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Default for Ping {
    fn default() -> Self {
        let config = PingConfig::default();
        Self {
            latency: zeros(),
            jitter: zeros(),
            replies: BoundedVecDeque::new(usize::from(config.window)),
            latest: None,
            via: None,
            target: Arc::new(Mutex::new(Target::new(&config))),
            results: None,
            worker: Worker::default(),
            svg_colors: SvgColors::new(&ChartColors::default(), ThemeMode::current()),
            graph_options: super::GRAPH_OPTIONS_LINE_BARS.clone(),
            config,
        }
    }
}

impl Ping {
    /// Whether a probe thread is running.
    pub fn is_active(&self) -> bool {
        self.worker.is_running()
    }

    /// Starts probing when it is not already running.
    pub fn restart(&mut self) {
        if self.is_active() {
            return;
        }
        let (sender, results) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("minimon-ping".to_owned())
            .spawn({
                let stop = Arc::clone(&stop);
                let target = Arc::clone(&self.target);
                move || probe_loop(&target, &stop, &sender)
            });
        match thread {
            Ok(_) => {
                self.results = Some(results);
                self.worker.stop = Some(stop);
            }
            Err(error) => error!("Ping: cannot start the probe thread: {error}"),
        }
    }

    /// Stops probing and forgets results that were not shown yet.
    pub fn stop(&mut self) {
        self.worker.stop();
        self.results = None;
    }

    /// The newest round-trip time, `—` while the newest probe is a lost one.
    pub fn latency_label(&self) -> String {
        self.latest
            .map_or_else(|| NO_VALUE.to_owned(), format_milliseconds)
    }

    /// The spread of the newest replies, `—` until two of them arrived.
    pub fn jitter_label(&self) -> String {
        if self.replies.len() < 2 {
            return NO_VALUE.to_owned();
        }
        format!(
            "{JITTER_PREFIX}{}",
            format_milliseconds(self.current_jitter())
        )
    }

    pub fn latency_value_style(&self) -> cosmic::theme::Text {
        self.config.value_style(ColorVariant::Graph1)
    }

    pub fn jitter_value_style(&self) -> cosmic::theme::Text {
        self.config.value_style(ColorVariant::Graph2)
    }

    /// The jitter after the newest probe.
    fn current_jitter(&self) -> f64 {
        self.jitter.back().copied().unwrap_or(0.0)
    }

    /// The newest round-trip time as the chart stores it: 0 for a lost probe.
    fn current_latency(&self) -> f64 {
        self.latency.back().copied().unwrap_or(0.0)
    }

    /// The interface the newest probe went through, `None` while unknown.
    pub fn interface_in_use(&self) -> Option<&str> {
        self.via.as_deref()
    }

    /// Forgets every reading, as after the host or interface changed.
    fn reset_history(&mut self) {
        self.latency = zeros();
        self.jitter = zeros();
        self.replies.clear();
        self.latest = None;
        self.via = None;
    }

    /// Keeps the `count` newest replies for the jitter window.
    fn resize_window(&mut self, count: usize) {
        let kept = count.min(self.replies.len());
        let newest = self.replies.iter().skip(self.replies.len() - kept).copied();
        self.replies = BoundedVecDeque::from_iter(newest, count);
        // The new window applies to the shown value at once, not at the next probe.
        if let Some(jitter) = self.jitter.back_mut() {
            *jitter = standard_deviation(&self.replies);
        }
    }

    /// Adds one probe result to both series.
    fn record(&mut self, sample: Sample) {
        self.via = sample.via;
        match sample.rtt {
            Some(rtt) => {
                self.replies.push_back(rtt);
                self.latest = Some(rtt);
                self.latency.push_back(rtt);
                self.jitter.push_back(standard_deviation(&self.replies));
            }
            None => {
                // The dropping line shows the loss. It says nothing about the
                // spread, so the window is left alone and its value is held.
                self.latest = None;
                self.latency.push_back(0.0);
                self.jitter.push_back(self.current_jitter());
            }
        }
    }
}

impl Sensor for Ping {
    fn update_config(&mut self, config: &dyn Any, _refresh_rate: u32) {
        let Some(config) = config.downcast_ref::<PingConfig>() else {
            return;
        };
        if Target::new(config) != *self.target.lock().unwrap_or_else(PoisonError::into_inner) {
            self.reset_history();
            *self.target.lock().unwrap_or_else(PoisonError::into_inner) = Target::new(config);
        }
        self.resize_window(usize::from(
            config
                .window
                .clamp(PING_WINDOW_RANGE.0, PING_WINDOW_RANGE.1),
        ));
        self.config = config.clone();
        self.svg_colors
            .set_colors(config.colors(), ThemeMode::current());
    }

    fn graph_kind(&self) -> ChartKind {
        self.config.chart
    }

    fn set_graph_kind(&mut self, kind: ChartKind) {
        assert!(kind == ChartKind::Line || kind == ChartKind::VerticalBar);
        self.config.chart = kind;
    }

    /// Adds the probe results that arrived since the last update.
    fn update(&mut self) {
        let Some(results) = &self.results else {
            return;
        };
        let samples: Vec<Sample> = results.try_iter().collect();
        for sample in samples {
            self.record(sample);
        }
    }

    fn demo_graph(&self) -> Box<dyn DemoGraph> {
        let mut demo = Ping::default();
        demo.update_config(&self.config, 0);
        Box::new(demo)
    }

    fn chart(
        &'_ self,
        _height_hint: u16,
        _width_hint: u16,
    ) -> cosmic::widget::Container<'_, crate::app::Message, cosmic::Theme, cosmic::Renderer> {
        let svg = if self.config.chart == ChartKind::VerticalBar {
            let series: [&VecDeque<f64>; 2] = [&self.latency, &self.jitter];
            let scale = crate::svg_graph::max_sample(&series);
            crate::svg_graph::level_bars(
                &[
                    crate::svg_graph::level_percent(self.current_latency(), scale),
                    crate::svg_graph::level_percent(self.current_jitter(), scale),
                ],
                &[
                    crate::svg_graph::LevelFill::Graph1,
                    crate::svg_graph::LevelFill::Graph2,
                ],
                false,
                &self.svg_colors,
            )
        } else {
            crate::svg_graph::double_line_ms(
                &self.latency,
                &self.jitter,
                GRAPH_SAMPLES,
                &self.svg_colors,
            )
        };
        super::svg_icon_container::<Message>(svg)
    }

    fn settings_ui(&'_ self) -> Element<'_, crate::app::Message> {
        let config = &self.config;

        settings::section()
            .add(
                settings::item::builder(fl!("enable-chart"))
                    .toggler(config.chart_visible(), Message::TogglePingChart),
            )
            .add(
                settings::item::builder(fl!("enable-value"))
                    .toggler(config.value_visible(), Message::TogglePingValue),
            )
            .add(crate::ui::value_colors_row(
                config.use_graph_colors,
                DeviceKind::Ping,
                None,
            ))
            .add(ui::chart_type_row(
                &self.graph_options,
                config.chart,
                move |choice| Message::SelectGraphType(DeviceKind::Ping, choice),
            ))
            .add(ui::chart_colors_row(
                ui::chart_swatch(config.colors(), ChartKind::Line, ThemeMode::current()),
                Message::ColorPickerOpen(DeviceKind::Ping, config.chart, None),
            ))
            .into()
    }
}

impl DemoGraph for Ping {
    fn demo(&self) -> String {
        let latency = VecDeque::from(LATENCY_DEMO);
        let jitter = VecDeque::from(JITTER_DEMO);
        if self.config.chart == ChartKind::VerticalBar {
            let scale = crate::svg_graph::max_sample(&[&latency, &jitter]);
            crate::svg_graph::level_bars(
                &[*latency.back().unwrap(), *jitter.back().unwrap()]
                    .map(|value| crate::svg_graph::level_percent(value, scale)),
                &[
                    crate::svg_graph::LevelFill::Graph1,
                    crate::svg_graph::LevelFill::Graph2,
                ],
                false,
                &self.svg_colors,
            )
        } else {
            crate::svg_graph::double_line_ms(&latency, &jitter, GRAPH_SAMPLES, &self.svg_colors)
        }
    }

    fn colors(&self) -> &ChartColors {
        self.config.colors()
    }

    fn set_colors(&mut self, colors: &ChartColors, mode: ThemeMode) {
        *self.config.colors_mut() = *colors;
        self.svg_colors.set_colors(colors, mode);
    }

    fn color_choices(&self) -> Vec<(&'static str, ColorVariant)> {
        (*COLOR_CHOICES).into()
    }

    fn id(&self) -> Option<String> {
        None
    }

    fn kind(&self) -> ChartKind {
        self.config.chart
    }
}

/// Probes the host once per interval until stopped, or until the sensor stops
/// listening for its results.
fn probe_loop(target: &Mutex<Target>, stop: &AtomicBool, results: &Sender<Sample>) {
    let mut prober = Prober::new();
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let target = target
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let sample = if target.host.trim().is_empty() {
            Sample {
                rtt: None,
                via: None,
            }
        } else {
            prober.probe(&target)
        };
        if results.send(sample).is_err() {
            break;
        }

        next += PROBE_INTERVAL;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            // A probe that ran long, as after a suspend, is not followed by a
            // burst of catch-up probes.
            next = now;
        }
    }
}

/// Sends one echo request per probe and waits for its reply.
#[derive(Debug)]
struct Prober {
    transport: Transport,
    /// Number of the next request, which its reply carries back.
    sequence: u16,
    /// Whether a failure to run `ping` was already logged.
    reported_unavailable: bool,
}

impl Prober {
    fn new() -> Self {
        info!("Ping: sending echo requests through an ICMP socket");
        Self {
            transport: Transport::Icmp,
            sequence: 0,
            reported_unavailable: false,
        }
    }

    fn probe(&mut self, target: &Target) -> Sample {
        // From the pinned interface when it has an address; an interface
        // without one cannot carry the probes.
        let source = target.interface.as_deref().and_then(interface_address);
        let via = match &target.interface {
            Some(name) if source.is_some() => Some(name.clone()),
            Some(_) => None,
            None => route_interface(&target.host),
        };

        if self.transport == Transport::Icmp {
            if let Ok(mut socket) = IcmpSocket::new(source) {
                let Ok(address) = resolve(&target.host) else {
                    // `ping` resolves the name with the same resolver.
                    return Sample { rtt: None, via };
                };
                match socket.request(address, self.sequence) {
                    Ok(reply) => {
                        self.sequence = self.sequence.wrapping_add(1);
                        return Sample { rtt: reply, via };
                    }
                    Err(error) => {
                        self.use_command(&format!("the ICMP request failed: {error}"));
                    }
                }
            } else {
                self.use_command("no ICMP socket");
            }
        }

        let rtt = match ping_command(target, source) {
            Ok(rtt) => rtt,
            Err(error) => {
                if !self.reported_unavailable {
                    warn!("Ping: cannot run the ping command: {error}");
                    self.reported_unavailable = true;
                }
                None
            }
        };
        Sample { rtt, via }
    }

    /// Sends the remaining probes with the `ping` command.
    fn use_command(&mut self, reason: &str) {
        info!("Ping: {reason}; falling back to the ping command");
        self.transport = Transport::Command;
    }
}

/// An unprivileged ICMP socket, Linux's `ping` socket: the kernel picks the
/// echo id and the checksum, and hands a reply over without its IP header.
#[derive(Debug)]
struct IcmpSocket {
    socket: Socket,
    /// Filled with zeros on creation, so that every byte is a valid `u8` to
    /// read back whatever the kernel wrote into it.
    buffer: [MaybeUninit<u8>; REPLY_BUFFER_SIZE],
}

impl IcmpSocket {
    fn new(source: Option<IpAddr>) -> io::Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::ICMPV4))?;
        if let Some(address) = source {
            // Sends from the pinned interface, as `ping -I <address>` does.
            socket.bind(&SocketAddr::new(address, 0).into())?;
        }
        Ok(Self {
            socket,
            buffer: [MaybeUninit::new(0); REPLY_BUFFER_SIZE],
        })
    }

    /// Sends one echo request and waits for its reply, which is `Ok(None)`
    /// when none arrives before the timeout.
    fn request(&mut self, address: SocketAddr, sequence: u16) -> io::Result<Option<f64>> {
        let packet = echo_request(sequence);
        let sent = Instant::now();
        self.socket.send_to(&packet, &address.into())?;
        let deadline = sent + PROBE_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            self.socket.set_read_timeout(Some(remaining))?;
            let (length, _) = match self.socket.recv_from(&mut self.buffer) {
                Ok(received) => received,
                // The wait ended without a reply, or was interrupted: ask
                // again while time is left.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            // SAFETY: no byte of the buffer was ever left uninitialized.
            let packet = unsafe { self.buffer.assume_init_ref() };
            if is_echo_reply(&packet[..length], sequence) {
                return Ok(Some(sent.elapsed().as_secs_f64() * 1000.0));
            }
        }
    }
}

fn echo_request(sequence: u16) -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = ECHO_REQUEST;
    packet[6..8].copy_from_slice(&sequence.to_be_bytes());
    packet[8..].copy_from_slice(PAYLOAD);
    packet
}

/// Whether `packet` is the reply to the request carrying `sequence`.
fn is_echo_reply(packet: &[u8], sequence: u16) -> bool {
    packet.len() == PACKET_LEN
        && packet[0] == ECHO_REPLY
        && packet[1] == 0
        && packet[6..8] == sequence.to_be_bytes()
        && &packet[8..] == PAYLOAD
}

/// The first IPv4 address of `host`, which may be an address itself.
fn resolve(host: &str) -> io::Result<SocketAddr> {
    // The resolver needs a port. A ping socket has none, and never uses it.
    (host, 0u16)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no IPv4 address"))
}

/// One probe with the system `ping`, which runs on the host when sandboxed.
/// The result is `Ok(None)` when the request was lost.
fn ping_command(target: &Target, source: Option<IpAddr>) -> io::Result<Option<f64>> {
    let mut command = if in_flatpak() {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", "ping"]);
        command
    } else {
        Command::new("ping")
    };
    // From the pinned interface's address; through the interface itself when
    // it has none and `ping` may bind to its name.
    if let Some(address) = source {
        command.args(["-I", &address.to_string()]);
    } else if let Some(interface) = &target.interface {
        command.args(["-I", interface]);
    }
    // `ping` follows the locale for its decimal separator; this one keeps its
    // output parseable.
    let output = command
        .args(["-c", "1", "-W", "1", "-n", target.host.trim()])
        .env("LC_ALL", "C")
        .output()?;
    Ok(parse_ping_time(&String::from_utf8_lossy(&output.stdout)))
}

fn in_flatpak() -> bool {
    std::env::var("FLATPAK_ID").is_ok()
}

/// The IPv4 address of an interface, from the same list the Network probe's
/// interface selection offers.
fn interface_address(name: &str) -> Option<IpAddr> {
    let networks = Networks::new_with_refreshed_list();
    networks
        .iter()
        .find(|(interface, _)| interface.as_str() == name)
        .and_then(|(_, data)| {
            data.ip_networks()
                .iter()
                .map(|network| network.addr)
                .find(IpAddr::is_ipv4)
        })
}

/// The interface the kernel sends to `host` through, without sending anything.
fn route_interface(host: &str) -> Option<String> {
    let address = route_source_address(host)?;
    let networks = Networks::new_with_refreshed_list();
    networks
        .iter()
        .find(|(_, data)| {
            data.ip_networks()
                .iter()
                .any(|network| network.addr == address)
        })
        .map(|(name, _)| name.clone())
}

/// The source address the kernel picks for `host`, by connecting a UDP socket
/// to it: `connect` on UDP only asks the routing table.
fn route_source_address(host: &str) -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    let address = resolve(host).ok()?;
    socket.connect((address.ip(), 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// The round-trip time of a `ping` reply line, in milliseconds.
fn parse_ping_time(output: &str) -> Option<f64> {
    let time = output.split("time=").nth(1)?;
    let (value, _) = time.split_once(" ms")?;
    value.trim().replace(',', ".").parse().ok()
}

/// Population standard deviation of the values, the spread `ping` reports as
/// its mdev.
fn standard_deviation(values: &BoundedVecDeque<f64>) -> f64 {
    let (sum, count) = values.iter().fold((0.0, 0.0), |(sum, count), &value| {
        (sum + value, count + 1.0)
    });
    if count < 2.0 {
        return 0.0;
    }
    let mean = sum / count;
    (values
        .iter()
        .map(|value| (value - mean) * (value - mean))
        .sum::<f64>()
        / count)
        .sqrt()
}

/// A duration in milliseconds: a decimal below 100 and none above, so it
/// stays as wide as the panel reserves for it.
fn format_milliseconds(value: f64) -> String {
    if value < 100.0 {
        format!("{value:.1} ms")
    } else {
        format!("{value:.0} ms")
    }
}

fn zeros() -> BoundedVecDeque<f64> {
    BoundedVecDeque::from_iter(std::iter::repeat_n(0.0, MAX_SAMPLES), MAX_SAMPLES)
}

const LATENCY_DEMO: [f64; 21] = [
    12.4, 12.1, 12.6, 13.0, 12.3, 12.2, 14.1, 12.8, 12.4, 12.0, 12.3, 12.7, 12.2, 12.5, 12.9, 12.1,
    12.4, 12.6, 12.3, 12.8, 12.5,
];
const JITTER_DEMO: [f64; 21] = [
    0.3, 0.4, 0.5, 0.8, 0.9, 0.7, 1.4, 1.6, 1.3, 0.9, 0.7, 0.8, 0.6, 0.7, 0.9, 0.6, 0.5, 0.6, 0.5,
    0.7, 0.6,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A sensor that received exactly these replies, in this order.
    fn sensor_with(replies: &[f64]) -> Ping {
        let mut ping = Ping::default();
        for rtt in replies {
            ping.record(reply(*rtt));
        }
        ping
    }

    /// A reply, as the worker reports it: no interface is known in the tests.
    fn reply(rtt: f64) -> Sample {
        Sample {
            rtt: Some(rtt),
            via: None,
        }
    }

    fn lost() -> Sample {
        Sample {
            rtt: None,
            via: None,
        }
    }

    fn target(host: &str, interface: Option<&str>) -> Target {
        Target {
            host: host.to_owned(),
            interface: interface.map(str::to_owned),
        }
    }

    fn color(style: cosmic::theme::Text) -> cosmic::iced::Color {
        match style {
            cosmic::theme::Text::Color(color) => color,
            _ => panic!("expected a graph color"),
        }
    }

    #[test]
    fn jitter_is_the_standard_deviation_of_the_newest_replies() {
        let ping = sensor_with(&[10.0, 10.0, 10.0, 16.0]);
        assert_eq!(standard_deviation(&ping.replies), 6.75f64.sqrt());
        assert_eq!(ping.latency_label(), "16.0 ms");
        assert_eq!(ping.jitter_label(), "±2.6 ms");
        // A single reply has no spread to show yet.
        assert_eq!(sensor_with(&[10.0]).jitter_label(), "—");
    }

    #[test]
    fn window_keeps_only_the_newest_replies() {
        let mut config = PingConfig::default();
        config.window = 5;
        let mut ping = sensor_with(&[10.0, 10.0, 10.0, 10.0, 10.0, 20.0]);
        ping.update_config(&config, 0);
        // The oldest reply is dropped: four 10s and a 20 have the spread sqrt(80 / 5).
        assert!(
            ping.replies
                .iter()
                .copied()
                .eq([10.0, 10.0, 10.0, 10.0, 20.0])
        );
        assert_eq!(ping.jitter_label(), "±4.0 ms");

        // A larger window waits for the replies to fill it.
        config.window = 6;
        ping.update_config(&config, 0);
        assert_eq!(ping.replies.max_len(), 6);
        assert_eq!(ping.replies.len(), 5);

        // A window outside the range the settings offer is brought back into it.
        config.window = 1;
        ping.update_config(&config, 0);
        assert_eq!(ping.replies.max_len(), usize::from(PING_WINDOW_RANGE.0));
    }

    #[test]
    fn a_lost_request_drops_the_latency_line_and_leaves_the_jitter_alone() {
        let mut ping = sensor_with(&[10.0, 12.0]);
        assert_eq!(ping.jitter_label(), "±1.0 ms");

        ping.record(lost());
        assert_eq!(ping.latency_label(), "—");
        // The bottom of the chart.
        assert_eq!(ping.current_latency(), 0.0);
        assert_eq!(ping.jitter_label(), "±1.0 ms");
        // The lost request is not part of the window.
        assert_eq!(ping.replies.len(), 2);

        ping.record(reply(12.0));
        assert_eq!(ping.latency_label(), "12.0 ms");
        assert_eq!(ping.jitter_label(), "±0.9 ms");
    }

    #[test]
    fn update_adds_every_result_that_arrived_in_between() {
        let mut ping = Ping::default();
        let (sender, results) = mpsc::channel();
        ping.results = Some(results);
        assert!(sender.send(reply(10.0)).is_ok());
        assert!(sender.send(lost()).is_ok());
        assert!(sender.send(reply(12.0)).is_ok());
        ping.update();
        assert_eq!(
            ping.latency
                .iter()
                .rev()
                .take(3)
                .copied()
                .collect::<Vec<_>>(),
            vec![12.0, 0.0, 10.0]
        );
        assert_eq!(ping.latency_label(), "12.0 ms");
        // Nothing arrives twice.
        ping.update();
        assert_eq!(ping.latency.len(), MAX_SAMPLES);
    }

    #[test]
    fn history_is_bounded_and_cleared_for_a_new_host() {
        let mut ping = Ping::default();
        for _ in 0..MAX_SAMPLES + 5 {
            ping.record(reply(10.0));
        }
        assert_eq!(ping.latency.len(), MAX_SAMPLES);
        assert_eq!(ping.jitter.len(), MAX_SAMPLES);

        let mut config = PingConfig::default();
        config.host = "example.com".to_owned();
        ping.update_config(&config, 0);
        assert_eq!(ping.target.lock().unwrap().host, "example.com");
        assert!(ping.latency.iter().all(|value| *value == 0.0));
        assert!(ping.jitter.iter().all(|value| *value == 0.0));
        assert_eq!(ping.latency_label(), "—");
        assert_eq!(ping.jitter_label(), "—");

        // The same host again leaves the history alone.
        ping.record(reply(10.0));
        ping.update_config(&config, 0);
        assert_eq!(ping.current_latency(), 10.0);
    }

    #[test]
    fn values_follow_their_own_series_colors() {
        let mut config = PingConfig::default();
        config.use_graph_colors = true;
        let mut ping = Ping::default();
        ping.update_config(&config, 0);
        assert_eq!(
            color(ping.latency_value_style()),
            color(config.value_style(ColorVariant::Graph1))
        );
        assert_eq!(
            color(ping.jitter_value_style()),
            color(config.value_style(ColorVariant::Graph2))
        );
    }

    #[test]
    fn ping_output_is_read_whatever_its_decimal_separator() {
        let output = "PING 127.0.0.1 (127.0.0.1) 56(84) bytes of data.\n\
                      64 bytes from 127.0.0.1: icmp_seq=1 ttl=64 time=0.045 ms\n\n\
                      --- 127.0.0.1 ping statistics ---\n\
                      1 packets transmitted, 1 received, 0% packet loss, time 0ms\n\
                      rtt min/avg/max/mdev = 0.045/0.045/0.045/0.000 ms\n";
        assert_eq!(parse_ping_time(output), Some(0.045));
        assert_eq!(
            parse_ping_time("64 bytes from 127.0.0.1: icmp_seq=1 ttl=64 time=12,3 ms\n"),
            Some(12.3)
        );
        // A lost request reports no time at all.
        assert_eq!(
            parse_ping_time("ping: 127.0.0.1: Name or service not known\n"),
            None
        );
    }

    #[test]
    fn a_reply_is_recognised_by_its_type_sequence_and_payload() {
        assert_eq!(8 + PAYLOAD.len(), PACKET_LEN);
        // Type, code, the checksum the kernel fills in, the id it picks, then the sequence.
        let request = echo_request(0x0102);
        assert_eq!(&request[..8], &[ECHO_REQUEST, 0, 0, 0, 0, 0, 1, 2][..]);
        assert_eq!(&request[8..], PAYLOAD);
        assert!(!is_echo_reply(&request, 0x0102));

        let mut reply = request;
        reply[0] = ECHO_REPLY;
        assert!(is_echo_reply(&reply, 0x0102));
        // The reply to another request does not count, nor does another packet.
        assert!(!is_echo_reply(&reply, 0x0103));
        reply[1] = 1;
        assert!(!is_echo_reply(&reply, 0x0102));
        reply[1] = 0;
        reply[8] = b'x';
        assert!(!is_echo_reply(&reply, 0x0102));
        reply[8] = b'm';
        assert!(!is_echo_reply(&reply[..PACKET_LEN - 1], 0x0102));
    }

    #[test]
    fn labels_keep_the_width_the_panel_reserves() {
        assert_eq!(format_milliseconds(12.34), "12.3 ms");
        assert_eq!(format_milliseconds(312.9), "313 ms");
    }

    #[test]
    fn a_stopped_worker_loses_its_pending_results() {
        let mut ping = Ping::default();
        ping.restart();
        assert!(ping.is_active());
        ping.stop();
        assert!(!ping.is_active());
        ping.update();
        assert_eq!(ping.latency_label(), "—");
    }

    /// Sends a real echo request and runs the real `ping`, both to the
    /// loopback address, which answers without a network.
    #[test]
    #[ignore = "needs an ICMP socket and the ping command"]
    fn loopback_answers_both_probes() {
        let address = resolve("127.0.0.1").unwrap();
        let mut socket = IcmpSocket::new(None).expect("an unprivileged ICMP socket");
        let rtt = socket
            .request(address, 1)
            .unwrap()
            .expect("a reply from the loopback address");
        assert!((0.0..1000.0).contains(&rtt));
        assert!(
            ping_command(&target("127.0.0.1", None), None)
                .unwrap()
                .is_some()
        );

        let mut prober = Prober::new();
        assert!(prober.probe(&target("127.0.0.1", None)).rtt.is_some());
        assert_eq!(prober.transport, Transport::Icmp);
        assert_eq!(prober.sequence, 1);
    }

    #[test]
    #[ignore = "probes the network"]
    fn the_worker_reports_the_round_trip_to_the_default_host() {
        let mut ping = Ping::default();
        ping.restart();
        let deadline = Instant::now() + Duration::from_secs(10);
        while ping.latest.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            ping.update();
        }
        ping.stop();
        assert!(ping.latest.is_some(), "no reply from {}", ping.config.host);
        assert_ne!(ping.latency_label(), NO_VALUE);

        // A stopped worker leaves nothing running.
        assert!(!ping.is_active());
    }

    #[test]
    #[ignore = "needs the ping command"]
    fn the_ping_command_is_used_once_the_socket_is_given_up() {
        let mut prober = Prober::new();
        prober.use_command("test");
        assert!(prober.probe(&target("127.0.0.1", None)).rtt.is_some());
        assert_eq!(prober.transport, Transport::Command);
    }

    #[test]
    #[ignore = "asks the resolver"]
    fn a_name_without_an_address_is_lost() {
        assert_eq!(
            Prober::new().probe(&target("minimon.invalid", None)).rtt,
            None
        );
    }
}
