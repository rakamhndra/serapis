use serapis_vmm_control::{ControlError, VmmControl};

struct Fake {
    paused: std::cell::Cell<bool>,
    fail: bool,
}

impl VmmControl for Fake {
    fn pause(&self) -> Result<(), ControlError> {
        if self.fail {
            return Err(ControlError::Rejected("pause"));
        }
        self.paused.set(true);
        Ok(())
    }

    fn resume(&self) -> Result<(), ControlError> {
        self.paused.set(false);
        Ok(())
    }

    fn inflate(&self, _bytes: u64) -> Result<(), ControlError> {
        Ok(())
    }
}

#[test]
fn pause_and_resume_are_symmetric() {
    let fake = Fake {
        paused: std::cell::Cell::new(false),
        fail: false,
    };
    fake.pause().unwrap();
    assert!(fake.paused.get());
    fake.resume().unwrap();
    assert!(!fake.paused.get());
}

#[test]
fn a_rejected_call_names_the_operation() {
    let fake = Fake {
        paused: std::cell::Cell::new(false),
        fail: true,
    };
    assert!(fake.pause().unwrap_err().to_string().contains("pause"));
}

#[test]
fn the_socket_path_helper_builds_the_crosvm_socket() {
    let path = serapis_vmm_control::socket_path(std::path::Path::new("/data/serapis"));

    assert_eq!(path, std::path::Path::new("/data/serapis/crosvm.sock"));
}
