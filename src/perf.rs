/// Frame-time monitor and automatic quality steps (Section 17).
pub struct PerfMonitor {
    samples_ms: [f64; 60],
    head: usize,
    count: usize,
    pub avg_ms: f64,
    pub fps: f64,
    pub quality_step: u8, // 0 = full, 1 = DoF off, 2 = frost 1/8, 3 = DPR 1, 4 = frame half-res
    last_change_ms: f64,
    under_12_since_ms: Option<f64>,
    pub draw_calls: u32,
}

impl PerfMonitor {
    pub fn new() -> Self {
        Self {
            samples_ms: [16.6; 60],
            head: 0,
            count: 0,
            avg_ms: 16.6,
            fps: 60.0,
            quality_step: 0,
            last_change_ms: 0.0,
            under_12_since_ms: None,
            draw_calls: 0,
        }
    }

    pub fn record_frame(&mut self, frame_ms: f64, now_ms: f64) {
        let clamped = frame_ms.clamp(0.5, 250.0);
        self.samples_ms[self.head] = clamped;
        self.head = (self.head + 1) % 60;
        if self.count < 60 {
            self.count += 1;
        }
        let sum: f64 = self.samples_ms[..self.count].iter().sum();
        self.avg_ms = sum / self.count as f64;
        self.fps = (1000.0 / self.avg_ms.max(1.0)).min(120.0);

        if self.count < 20 {
            return;
        }

        // Step down when average > 18 ms, waiting 2 s between steps
        if self.avg_ms > 18.0 && self.quality_step < 4 && (now_ms - self.last_change_ms) > 2000.0 {
            self.quality_step += 1;
            self.last_change_ms = now_ms;
            self.under_12_since_ms = None;
            return;
        }

        // Step back up when average stays under 12 ms for 5 s
        if self.quality_step > 0 {
            if self.avg_ms < 12.0 {
                match self.under_12_since_ms {
                    None => self.under_12_since_ms = Some(now_ms),
                    Some(since) if (now_ms - since) > 5000.0 => {
                        self.quality_step -= 1;
                        self.last_change_ms = now_ms;
                        self.under_12_since_ms = None;
                    }
                    _ => {}
                }
            } else {
                self.under_12_since_ms = None;
            }
        }
    }

    pub fn dof_enabled(&self) -> bool {
        self.quality_step < 1
    }

    pub fn frost_divisor(&self) -> i32 {
        if self.quality_step >= 2 { 8 } else { 4 }
    }

    pub fn force_dpr_1(&self) -> bool {
        self.quality_step >= 3
    }

    pub fn frame_half_res(&self) -> bool {
        self.quality_step >= 4
    }
}
