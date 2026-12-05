use std::time::{Duration, Instant};

const SESSION: Duration = Duration::from_secs(25 * 60);

#[derive(Default)]
pub struct Pomodoro(State);

#[derive(Default)]
enum State {
    #[default]
    Ready,
    Running {
        deadline: Instant,
    },
    Paused {
        remaining: Duration,
    },
    Finished,
}

impl Pomodoro {
    pub fn toggle(&mut self, now: Instant) {
        self.advance(now);
        self.0 = match self.0 {
            State::Ready | State::Finished => State::Running {
                deadline: now + SESSION,
            },
            State::Running { deadline } => State::Paused {
                remaining: deadline - now,
            },
            State::Paused { remaining } => State::Running {
                deadline: now + remaining,
            },
        };
    }

    pub fn reset(&mut self) {
        self.0 = State::Ready;
    }

    pub fn advance(&mut self, now: Instant) {
        if matches!(self.0, State::Running { deadline } if now >= deadline) {
            self.0 = State::Finished;
        }
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        match self.0 {
            State::Ready => SESSION,
            State::Running { deadline } => deadline.saturating_duration_since(now),
            State::Paused { remaining } => remaining,
            State::Finished => Duration::ZERO,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.0, State::Running { .. })
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.0, State::Finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_a_full_session() {
        let now = Instant::now();
        let mut timer = Pomodoro::default();
        assert_eq!(timer.remaining(now), SESSION);
        timer.toggle(now);
        assert!(timer.is_running());
        assert_eq!(
            timer.remaining(now + Duration::from_secs(1)),
            SESSION - Duration::from_secs(1)
        );
    }

    #[test]
    fn pauses_and_resumes_with_the_exact_remaining_duration() {
        let now = Instant::now();
        let mut timer = Pomodoro::default();
        let elapsed = Duration::from_millis(2750);
        let resume = now + Duration::from_secs(3600);
        timer.toggle(now);
        timer.toggle(now + elapsed);
        assert!(!timer.is_running());
        assert_eq!(timer.remaining(resume), SESSION - elapsed);
        timer.toggle(resume);
        assert!(timer.is_running());
        assert_eq!(
            timer.remaining(resume + Duration::from_secs(5)),
            SESSION - elapsed - Duration::from_secs(5)
        );
    }

    #[test]
    fn resets_a_running_session() {
        let now = Instant::now();
        let mut timer = Pomodoro::default();
        timer.toggle(now);
        timer.reset();
        assert!(!timer.is_running());
        assert_eq!(timer.remaining(now + SESSION), SESSION);
    }

    #[test]
    fn finishes_when_the_first_update_arrives_after_the_deadline() {
        let now = Instant::now();
        let mut timer = Pomodoro::default();
        timer.toggle(now);
        timer.advance(now + SESSION + Duration::from_secs(600));
        assert!(timer.is_finished());
        assert_eq!(timer.remaining(now + SESSION), Duration::ZERO);
        timer.toggle(now + SESSION);
        assert!(timer.is_running());
        assert_eq!(timer.remaining(now + SESSION), SESSION);
    }
}
