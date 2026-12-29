use std::time::Instant;

#[derive(Default)]
pub struct DragTimes {
    last_frame: Option<Instant>,
    waiting_since: Option<Instant>,
    between_frames: Vec<f32>,
    move_to_frame: Vec<f32>,
}

impl DragTimes {
    pub fn moved(&mut self) {
        self.waiting_since.get_or_insert_with(Instant::now);
    }

    pub fn painted(&mut self) {
        let Some(moved) = self.waiting_since.take() else {
            return;
        };
        self.move_to_frame.push(ms(moved));
        if let Some(last) = self.last_frame.replace(Instant::now()) {
            self.between_frames.push(ms(last));
        }
    }

    pub fn report(self, what: &str) {
        print(what, "between frames", self.between_frames);
        print(what, "move to drawn", self.move_to_frame);
    }
}

pub fn ms(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.
}

fn print(what: &str, name: &str, mut times: Vec<f32>) {
    times.sort_by(f32::total_cmp);
    if let Some(worst) = times.last() {
        let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
        eprintln!(
            "[timing] {what}, {name}: median {:.1} ms, p95 {:.1} ms, worst {worst:.1} ms, {} frames",
            at(0.5),
            at(0.95),
            times.len()
        );
    }
}
