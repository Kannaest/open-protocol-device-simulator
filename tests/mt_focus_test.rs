use open_protocol_device_simulator::{DeviceState, ObservableState, SimulatorEvent, handler, protocol};
use open_protocol_device_simulator::protocol::revision::ProtocolConfiguration;
use open_protocol_device_simulator::subscriptions::Subscriptions;
use open_protocol_device_simulator::tightening_tracker::OperationMode;

fn setup() -> (handler::HandlerRegistry, ObservableState) {
    let (events, _) = tokio::sync::broadcast::channel::<SimulatorEvent>(100);
    let state = ObservableState::new(DeviceState::new_shared(), events);
    let registry = handler::create_registry_with_repositories_and_protocol(
        state.clone(),
        open_protocol_device_simulator::pset::create_default_repository(),
        open_protocol_device_simulator::job::create_default_repository(),
        ProtocolConfiguration::mt_focus_6000(),
    );
    (registry, state)
}

fn request(registry: &handler::HandlerRegistry, subscriptions: &mut Subscriptions, raw: &[u8]) -> protocol::Response {
    let message = protocol::parser::parse_message(raw).unwrap();
    match registry.dispatch(&message, subscriptions).unwrap() {
        handler::HandlerResult::Response(response) => response,
        handler::HandlerResult::NoResponse => panic!("Expected a response"),
    }
}

#[test]
fn mt_focus_startup_and_job_subscription() {
    let (registry, state) = setup();
    let mut subscriptions = Subscriptions::new();
    assert_eq!(request(&registry, &mut subscriptions, b"00200001006         ").mid, 2);
    for (raw, accepted) in [
        (b"00230224001         022", b"0224"),
        (b"00290008001         003500200", b"0008"),
    ] {
        let response = request(&registry, &mut subscriptions, raw);
        assert_eq!(response.mid, 5);
        assert_eq!(response.data, accepted);
    }
    assert_eq!(subscriptions.job_info_revision(), Some(2));
    let initial = handler::mt_focus::job_info(&state.read(), &ProtocolConfiguration::mt_focus_6000().samples());
    assert_eq!(initial.mid, 35);
    assert_eq!(initial.revision, 2);
    assert_eq!(&initial.data[..6], b"010000");
    assert_eq!(initial.data[11], b' ');
    assert_eq!(request(&registry, &mut subscriptions, b"00209999            ").mid, 9999);
}

#[test]
fn tool_control_changes_simulator_state() {
    let (registry, state) = setup();
    let mut subscriptions = Subscriptions::new();
    for (raw, enabled) in [
        (b"00230224001         008".as_slice(), false),
        (b"00230225001         008".as_slice(), true),
    ] {
        assert_eq!(request(&registry, &mut subscriptions, raw).mid, 5);
        assert_eq!(state.read().tool_enabled, enabled);
    }
    assert_eq!(state.read().operation_mode(), OperationMode::Pset);
    let invalid = request(&registry, &mut subscriptions, b"00230224001         999");
    assert_eq!(invalid.mid, 4);
    assert_eq!(invalid.data, b"022401");
}

#[test]
fn subscriptions_are_isolated_and_unsubscribe_accepts_zero_revision() {
    let (registry, _) = setup();
    let mut a = Subscriptions::new();
    let b = Subscriptions::new();
    let raw = format!("00600008001         120100131{}1", "0".repeat(30));
    assert_eq!(request(&registry, &mut a, raw.as_bytes()).data, b"0008");
    assert!(a.operation_result);
    assert!(!b.operation_result);
    assert_eq!(a.active_count(), 1);
    assert_eq!(request(&registry, &mut a, b"00290009001         120100000").data, b"0009");
    assert!(!a.operation_result);
    let ack = protocol::parser::parse_message(b"00201203001         ").unwrap();
    assert!(matches!(registry.dispatch(&ack, &mut a).unwrap(), handler::HandlerResult::NoResponse));
}

#[test]
fn malformed_generic_messages_do_not_mutate_subscriptions() {
    let (registry, _) = setup();
    let mut subs = Subscriptions::new();
    for (raw, expected) in [
        (b"00290008001         003500201".as_slice(), b"000801".as_slice()),
        (b"00290008001         003500100", b"000897"),
        (b"00290008001         120100100", b"000801"),
        (b"00290008001         xxxx00100", b"000801"),
        (b"00290008001         999800100", b"000899"),
    ] {
        let response = request(&registry, &mut subs, raw);
        assert_eq!(response.mid, 4);
        assert_eq!(response.data, expected);
        assert_eq!(subs.active_count(), 0);
    }
}

#[test]
fn mt_revision_six_identity_uses_specification_byte_offsets() {
    let (registry, _) = setup();
    let response = request(&registry, &mut Subscriptions::new(), b"00200001006         ");
    let wire = protocol::serializer::serialize_response(&response);
    assert_eq!(wire.len(), 221);
    assert_eq!(&wire[163..173], b"1000411030");
    assert_eq!(&wire[179..191], b"140000000001");
    assert_eq!(&wire[191..193], b"15");
    assert!(open_protocol_device_simulator::protocol::revision::validate_profile(&ProtocolConfiguration::mt_focus_6000().profile()).is_ok());
}

#[test]
fn default_simulator_does_not_silently_emulate_mt_digital_inputs() {
    let (_, state) = setup();
    let registry = handler::create_default_registry(state.clone());
    let response = request(&registry, &mut Subscriptions::new(), b"00230224001         008");
    assert_eq!(response.mid, 4);
    assert!(state.read().tool_enabled);
}

#[test]
fn latest_result_cache_survives_without_subscribers() {
    let (_, state) = setup();
    let result = handler::data::TighteningResult::example();
    state.broadcast(SimulatorEvent::TighteningCompleted { result });
    assert_eq!(state.latest_result().unwrap().tightening_id, Some(12345));
}
