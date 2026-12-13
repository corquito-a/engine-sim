//! Port of `include/constants.h`.

/// `constants::pi`
pub const PI: f64 = 3.14159265359;

/// Universal gas constant, J/(mol·K) — `constants::R`
pub const R: f64 = 8.31446261815324;

/// `constants::root_2`
pub const ROOT_2: f64 = 1.41421356237309504880168872420969807856967187537694807317667973799;

/// `constants::e`
pub const E: f64 = 2.71828182845904523536028747135266249775724709369995;

// The immutable legacy constant above remains the parity/default convention.
// Opt-in experiments are scoped to an owning simulator, never process-global.
std::thread_local! {
    static CORRECTED_PI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn pi() -> f64 {
    if corrected_pi_active() {
        std::f64::consts::PI
    } else {
        PI
    }
}

pub fn corrected_pi_active() -> bool {
    CORRECTED_PI.with(|v| v.get())
}

/// Restores the calling thread's convention, including during unwinding.
/// Not Send: a guard must be dropped on the thread where it was entered.
pub struct PiScope {
    previous: bool,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl PiScope {
    pub fn enter(corrected: bool) -> Self {
        let previous = CORRECTED_PI.with(|v| v.replace(corrected));
        Self {
            previous,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for PiScope {
    fn drop(&mut self) {
        CORRECTED_PI.with(|v| v.set(self.previous));
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;
    #[test]
    fn scopes_restore_on_return_and_panic() {
        assert_eq!(pi().to_bits(), PI.to_bits());
        {
            let _scope = PiScope::enter(true);
            assert_eq!(pi().to_bits(), std::f64::consts::PI.to_bits());
            let _ = std::panic::catch_unwind(|| {
                let _scope = PiScope::enter(false);
                panic!("test restoration");
            });
            assert_eq!(pi().to_bits(), std::f64::consts::PI.to_bits());
        }
        assert_eq!(pi().to_bits(), PI.to_bits());
    }
}
