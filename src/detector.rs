use std::time::{Duration, Instant};

/// Dwell/cooldown state machine.
///
/// It separates "the pointer is inside the corner" from "the detector is
/// armed". After firing, the pointer must leave the corner and the cooldown
/// must elapse before another activation is possible. A short exit grace
/// period prevents a jittering mouse at an interior monitor corner (where it
/// can cross the exact boundary by a pixel) from constantly restarting the
/// dwell timer.
pub struct Detector {
	delay: Duration,
	cooldown: Duration,
	exit_grace: Duration,
	armed: bool,
	inside_since: Option<Instant>,
	outside_since: Option<Instant>,
	last_fire: Option<Instant>,
}

impl Detector {
	pub fn new(delay: Duration, cooldown: Duration) -> Self {
		Self {
			delay,
			cooldown,
			exit_grace: Duration::from_millis(120),
			armed: true,
			inside_since: None,
			outside_since: None,
			last_fire: None,
		}
	}

	/// Re-initializes the dwell state without firing. Used at startup and when
	/// the display topology changes. If the pointer is already in a corner it
	/// is not considered a deliberate dwell, so it must leave first.
	pub fn reprime(&mut self, inside: bool, now: Instant) {
		self.inside_since = None;
		self.outside_since = None;
		self.armed = !inside && self.cooldown_elapsed(now);
	}

	/// Advances the state machine. Returns true exactly once when Task View
	/// should be opened.
	pub fn tick(&mut self, inside: bool, now: Instant) -> bool {
		if inside {
			self.outside_since = None;

			if !self.armed {
				return false;
			}

			let started = *self.inside_since.get_or_insert(now);
			if now.saturating_duration_since(started) >= self.delay {
				self.inside_since = None;
				self.armed = false;
				self.last_fire = Some(now);
				return true;
			}
			false
		} else {
			if self.inside_since.is_some() {
				let left_at = *self.outside_since.get_or_insert(now);
				if now.saturating_duration_since(left_at) >= self.exit_grace {
					self.inside_since = None;
					self.outside_since = None;
				}
			}

			if !self.armed && self.cooldown_elapsed(now) {
				self.armed = true;
			}
			false
		}
	}

	fn cooldown_elapsed(&self, now: Instant) -> bool {
		match self.last_fire {
			Some(fired_at) => now.saturating_duration_since(fired_at) >= self.cooldown,
			None => true,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const DELAY_MS: u64 = 400;
	const COOLDOWN_MS: u64 = 1200;

	fn ms(value: u64) -> Duration {
		Duration::from_millis(value)
	}

	fn detector(base: Instant) -> Detector {
		let mut detector = Detector::new(ms(DELAY_MS), ms(COOLDOWN_MS));
		detector.reprime(false, base);
		detector
	}

	#[test]
	fn fires_after_the_dwell_delay() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(!detector.tick(true, base + ms(399)));
		assert!(detector.tick(true, base + ms(400)));
	}

	#[test]
	fn does_not_fire_for_a_short_pass_through_the_corner() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(!detector.tick(false, base + ms(100)));
		assert!(!detector.tick(false, base + ms(500)));

		// A later, deliberate visit still works normally.
		assert!(!detector.tick(true, base + ms(600)));
		assert!(!detector.tick(true, base + ms(999)));
		assert!(detector.tick(true, base + ms(1000)));
	}

	#[test]
	fn tolerates_a_tiny_jitter_across_an_interior_corner() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(!detector.tick(false, base + ms(100)));
		assert!(!detector.tick(true, base + ms(150)));
		assert!(!detector.tick(false, base + ms(200)));
		assert!(!detector.tick(true, base + ms(250)));
		assert!(detector.tick(true, base + ms(DELAY_MS)));
	}

	#[test]
	fn leaving_for_longer_than_the_grace_restarts_the_dwell() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(!detector.tick(true, base + ms(200)));
		assert!(!detector.tick(false, base + ms(201)));
		assert!(!detector.tick(false, base + ms(400)));
		assert!(!detector.tick(true, base + ms(500)));
		assert!(!detector.tick(true, base + ms(899)));
		assert!(detector.tick(true, base + ms(900)));
	}

	#[test]
	fn after_firing_it_waits_for_leave_and_cooldown() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(detector.tick(true, base + ms(DELAY_MS)));

		// Staying in the corner must not retrigger, even after the cooldown.
		assert!(!detector.tick(true, base + ms(1000)));
		assert!(!detector.tick(true, base + ms(3000)));

		// Leaving before the cooldown expires does not arm it yet.
		assert!(!detector.tick(false, base + ms(500)));
		assert!(!detector.tick(true, base + ms(600)));
		assert!(!detector.tick(true, base + ms(900)));

		// Stay outside until the cooldown has elapsed.
		assert!(!detector.tick(false, base + ms(1700)));
		assert!(!detector.tick(true, base + ms(1800)));
		assert!(!detector.tick(true, base + ms(2199)));
		assert!(detector.tick(true, base + ms(2200)));
	}

	#[test]
	fn does_not_fire_if_started_while_already_in_the_corner() {
		let base = Instant::now();
		let mut detector = Detector::new(ms(DELAY_MS), ms(COOLDOWN_MS));
		detector.reprime(true, base);

		assert!(!detector.tick(true, base + ms(1000)));
		assert!(!detector.tick(false, base + ms(1100)));
		assert!(!detector.tick(true, base + ms(1200)));
		assert!(!detector.tick(true, base + ms(1599)));
		assert!(detector.tick(true, base + ms(1600)));
	}

	#[test]
	fn display_change_while_inside_corner_requires_leaving_first() {
		let base = Instant::now();
		let mut detector = detector(base);

		assert!(!detector.tick(true, base));
		assert!(!detector.tick(true, base + ms(300)));
		detector.reprime(true, base + ms(350));

		assert!(!detector.tick(true, base + ms(1000)));
		assert!(!detector.tick(false, base + ms(1100)));
		assert!(!detector.tick(true, base + ms(1200)));
		assert!(detector.tick(true, base + ms(1600)));
	}
}
