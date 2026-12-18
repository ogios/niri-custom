//! Opt-in NVIDIA performance hints. Never run driver calls on the Wayland thread.
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::{Duration, Instant};

const QUIET: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug)]
pub(crate) enum Activity {
    Input,
    Animation,
    Content,
}

#[derive(Default)]
struct Gate {
    last_activity: [Option<Instant>; 3],
    last_request: Option<Instant>,
}

impl Gate {
    fn request(&mut self, activity: Activity, now: Instant) -> bool {
        // Keep separate quiet periods: a playing video should not suppress a gesture.
        let previous = self.last_activity[activity as usize].replace(now);
        if previous.is_some_and(|t| now.duration_since(t) < QUIET)
            || self
                .last_request
                .is_some_and(|t| now.duration_since(t) < QUIET)
        {
            return false;
        }
        self.last_request = Some(now);
        true
    }
}

#[derive(Default)]
pub(crate) struct GpuWake {
    tx: Option<SyncSender<(Activity, Instant)>>,
    gate: Gate,
}

impl GpuWake {
    pub(crate) fn new(enabled: bool) -> Self {
        if !enabled {
            return Self::default();
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            let (tx, rx) = sync_channel::<(Activity, Instant)>(1);
            let worker = std::thread::Builder::new()
                .name("niri-gpu-wake".into())
                .spawn(move || {
                    let device = match driver::Device::open() {
                        Ok(device) => device,
                        Err(err) => {
                            warn!("NVIDIA wake disabled: {err}");
                            return;
                        }
                    };
                    debug!("NVIDIA wake ready");
                    while let Ok((activity, queued)) = rx.recv() {
                        if queued.elapsed() > Duration::from_millis(100) {
                            continue;
                        }
                        let start = Instant::now();
                        if let Err(err) = device.boost() {
                            warn!("NVIDIA wake disabled: {err}");
                            return;
                        }
                        debug!(
                            ?activity,
                            ioctl_us = start.elapsed().as_micros() as u64,
                            total_us = queued.elapsed().as_micros() as u64,
                            "NVIDIA wake"
                        );
                    }
                });
            match worker {
                Ok(_) => {
                    return Self {
                        tx: Some(tx),
                        gate: Gate::default(),
                    }
                }
                Err(err) => warn!("cannot start NVIDIA wake thread: {err}"),
            }
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        warn!("NVIDIA wake unsupported on this platform");
        Self::default()
    }

    pub(crate) fn enabled(&self) -> bool {
        self.tx.is_some()
    }

    pub(crate) fn notify(&mut self, activity: Activity) {
        let Some(tx) = &self.tx else { return };
        let now = Instant::now();
        if self.gate.request(activity, now)
            && matches!(
                tx.try_send((activity, now)),
                Err(std::sync::mpsc::TrySendError::Disconnected(_))
            )
        {
            self.tx = None;
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod driver {
    use std::fs::{self, File};
    use std::io;
    use std::os::fd::AsRawFd;

    use anyhow::{ensure, Result};

    // NVIDIA open kernel modules 620.85.02: nvos.h NVOS21/NVOS54 have the
    // same layout. cl0080.h and cl2080.h define the allocation parameters.
    #[repr(C)]
    struct Request {
        client: u32,
        object: u32,
        command: u32,
        flags: u32,
        params: *mut libc::c_void,
        size: u32,
        status: u32,
    }
    const _: () = assert!(size_of::<Request>() == 32);
    const ALLOC: libc::c_ulong = 0xc020462b;
    const CONTROL: libc::c_ulong = 0xc020462a;
    const REGISTER_FD: libc::c_ulong = 0xc00446c9;

    pub(super) struct Device {
        _gpu: File,
        ctl: File,
        client: u32,
    }

    impl Device {
        pub(super) fn open() -> Result<Self> {
            ensure!(
                fs::read_to_string("/sys/module/nvidia/version")?.trim() == "620.85.02",
                "untested NVIDIA driver version"
            );
            let devices =
                fs::read_dir("/proc/driver/nvidia/gpus")?.collect::<io::Result<Vec<_>>>()?;
            ensure!(devices.len() == 1, "expected one NVIDIA GPU");
            let open = |path: &str| File::options().read(true).write(true).open(path);
            let ctl = open("/dev/nvidiactl")?;
            let gpu = open("/dev/nvidia0")?;
            let mut fd = ctl.as_raw_fd();
            // SAFETY: NV_ESC_REGISTER_FD takes one int; both files stay open.
            if unsafe { libc::ioctl(gpu.as_raw_fd(), REGISTER_FD, &mut fd) } < 0 {
                return Err(io::Error::last_os_error().into());
            }
            let mut device = Self {
                _gpu: gpu,
                ctl,
                client: 0,
            };
            device.client = device.request(ALLOC, 0, 0, 0x41, &mut [])?;
            device.request(ALLOC, device.client, 1, 0x80, &mut [0; 14])?;
            device.request(ALLOC, 1, 2, 0x2080, &mut [0])?;
            Ok(device)
        }

        fn request(
            &self,
            op: libc::c_ulong,
            object: u32,
            command: u32,
            flags: u32,
            params: &mut [u32],
        ) -> Result<u32> {
            let mut req = Request {
                client: self.client,
                object,
                command,
                flags,
                params: if params.is_empty() {
                    std::ptr::null_mut()
                } else {
                    params.as_mut_ptr().cast()
                },
                size: size_of_val(params) as u32,
                status: 0,
            };
            // SAFETY: repr(C) matches the checked driver ABI; req and its counted
            // buffer remain writable until ioctl returns. RM copies parameters.
            if unsafe { libc::ioctl(self.ctl.as_raw_fd(), op, &mut req) } < 0 {
                return Err(io::Error::last_os_error().into());
            }
            ensure!(
                req.status == 0,
                "NVIDIA RM {op:#x} status {:#x}",
                req.status
            );
            Ok(req.command)
        }

        pub(super) fn boost(&self) -> Result<()> {
            // ctrl2080perf.h: BOOST_TO_MAX | ASYNC, duration in seconds.
            self.request(CONTROL, 2, 0x2080200a, 0, &mut [2 | (1 << 5), 1])?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Activity::*;
    use super::*;

    #[test]
    fn same_transition_only_wakes_once() {
        let mut gate = Gate::default();
        let t = Instant::now();
        assert!(gate.request(Input, t));
        assert!(!gate.request(Content, t));
        assert!(!gate.request(Animation, t));
        assert!(gate.request(Animation, t + QUIET));
    }

    #[test]
    fn continuous_content_does_not_renew_or_mask_input() {
        let mut gate = Gate::default();
        let t = Instant::now();
        assert!(gate.request(Content, t));
        for i in 1..60 {
            assert!(!gate.request(Content, t + Duration::from_secs(i)));
        }
        assert!(gate.request(Input, t + Duration::from_secs(60)));
        assert!(gate.request(Content, t + Duration::from_secs(64)));
    }
}
