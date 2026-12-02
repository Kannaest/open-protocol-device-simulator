//! MT Focus 6000 integration subset, based on 9839 0732 01 (2025-06-13).
//! Generic subscription ACKs identify MID 0008/0009, per the device supplement.
use super::{HandlerContext, HandlerError, HandlerResult, MidHandler};
use super::data::{CommandAccepted, ErrorResponse};
use super::data::error_response::ErrorCode;
use crate::observable_state::ObservableState;
use crate::protocol::{Message, Response};
use crate::protocol::field::FieldBuilder;
use crate::protocol::revision::ProtocolSampleData;
use crate::tightening_tracker::OperationMode;

pub struct MtFocusHandler {
    state: ObservableState,
}

impl MtFocusHandler {
    pub fn new(state: ObservableState) -> Self { Self { state } }
}

fn error(mid: u16, code: ErrorCode) -> HandlerResult {
    HandlerResult::Response(Response::from_data(4, 1, ErrorResponse::new(mid, code)))
}

fn accepted(mid: u16) -> HandlerResult {
    HandlerResult::Response(Response::from_data(5, 1, CommandAccepted::with_mid(mid)))
}

/// MID + wanted revision + extra-data byte length; reject truncated or trailing data.
fn subscription(data: &[u8]) -> Option<(u16, u16, &[u8])> {
    if data.len() < 9 || !data[..9].iter().all(u8::is_ascii_digit) { return None; }
    let number = |bytes| std::str::from_utf8(bytes).ok()?.parse::<u16>().ok();
    let mid = number(&data[..4])?;
    let revision = number(&data[4..7])?;
    let length = number(&data[7..9])? as usize;
    (data.len() == 9 + length).then_some((mid, revision, &data[9..]))
}

impl MidHandler for MtFocusHandler {
    fn handle(&self, message: &Message) -> Result<Response, HandlerError> {
        let mut subscriptions = crate::subscriptions::Subscriptions::new();
        match self.handle_with_context(message, &mut HandlerContext::new(&mut subscriptions))? {
            HandlerResult::Response(response) => Ok(response),
            HandlerResult::NoResponse => Err(HandlerError::Processing("ACK has no response".into())),
        }
    }

    fn handle_with_context(&self, message: &Message, context: &mut HandlerContext<'_>) -> Result<HandlerResult, HandlerError> {
        let invalid = || error(message.mid, ErrorCode::InvalidData);
        match message.mid {
            5 if matches!(message.data.as_slice(), b"1201" | b"1202") => Ok(HandlerResult::NoResponse),
            8 | 9 => {
                let Some((target, revision, extra)) = subscription(&message.data) else { return Ok(invalid()); };
                if !matches!(target, 15 | 35 | 1201) { return Ok(error(message.mid, ErrorCode::GenericError)); }
                let subs = &mut context.subscriptions;
                if message.mid == 9 {
                    // Revision 000 is valid for unsubscribe. The field describes extra
                    // data, not the revision of the active subscription.
                    if !extra.is_empty() || revision > 1 { return Ok(invalid()); }
                    match target {
                        15 => subs.unsubscribe_pset_selection(),
                        35 => { subs.unsubscribe_job_info(); },
                        1201 => subs.operation_result = false,
                        _ => unreachable!(),
                    }
                    return Ok(accepted(9));
                }
                let revision = revision.max(1);
                let supported = if target == 35 { 2 } else { 1 };
                if revision != supported { return Ok(error(8, ErrorCode::MidRevisionUnsupported)); }
                if target == 1201 {
                    // Rev 1 alternatives are interpreted as new-data-only by MT
                    // Focus. Timestamp/index/send-object are ignored by this device.
                    if extra.len() != 31 || !extra[0].is_ascii_digit() || !matches!(extra[30], b'0' | b'1') {
                        return Ok(invalid());
                    }
                    subs.operation_result = true;
                } else {
                    if !extra.is_empty() { return Ok(invalid()); }
                    if target == 35 { subs.job_info_revision = Some(2); }
                    else { subs.subscribe_pset_selection_revision(1); }
                }
                Ok(accepted(8))
            }
            224 | 225 => {
                match message.data.as_slice() {
                    b"008" if message.mid == 224 => self.state.disable_tool(),
                    b"008" => self.state.enable_tool(),
                    b"022" if message.mid == 224 => {
                        let job_mode = self.state.read().operation_mode() == OperationMode::Job;
                        self.state.abort_job();
                        if job_mode { self.state.set_job_mode(); }
                    }
                    // Resetting a flank-triggered function has no effect.
                    b"022" => {},
                    _ => return Ok(invalid()),
                }
                Ok(accepted(message.mid))
            }
            1203 if message.data.is_empty() => Ok(HandlerResult::NoResponse),
            _ => Ok(invalid()),
        }
    }
}

pub fn job_info(state: &crate::state::DeviceState, samples: &ProtocolSampleData) -> Response {
    let data = if let Some(runtime) = state.job_runtime_state() {
        let codec = crate::job_codec::codec_for_revision(2).unwrap();
        let mut data = codec.serialize_job_info(&runtime, samples).expect("validated job runtime");
        data[11] = b' '; // MT Focus does not support the job batch mode field.
        data
    } else {
        FieldBuilder::new()
            .add_uint(Some(1), 0, 4)
            .add_uint(Some(2), 0, 1)
            .add_str(Some(3), "", 1)
            .add_uint(Some(4), 0, 4)
            .add_uint(Some(5), 0, 4)
            .add_str(Some(6), &chrono::Local::now().format("%Y-%m-%d:%H:%M:%S").to_string(), 19)
            .build()
    };
    Response::new(35, 2, data)
}
