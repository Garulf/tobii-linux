//! Head pose as opentrack UDP packets: units, axes, silence without a face, and the sender
//! counting as a head pose client.

mod common;

use std::net::UdpSocket;
use std::time::Duration;

use common::*;
use tobii_headpose::pipeline::HeadPoseSample;
use tobii_linux::service::PrpService;
use tobii_linux::service::opentrack::{PACKET_SIZE, packet, pose};
use tobii_protocol::commands::Stream;

fn sample(valid: bool, position_mm: [f32; 3], rotation_rad: [f32; 3]) -> HeadPoseSample {
    HeadPoseSample { timestamp_us: 1_000_000, valid, position_mm, rotation_rad }
}

fn decode(packet: &[u8]) -> Vec<f64> {
    packet.as_chunks::<8>().0.iter().map(|bytes| f64::from_le_bytes(*bytes)).collect()
}

fn assert_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-4, "{actual:?} != {expected:?}");
    }
}

#[test]
fn poses_follow_opentrack_tobii_tracker_axes_and_units() {
    let head = sample(true, [10.0, 20.0, 600.0], [0.1, -0.2, 0.3]);
    let degrees = |rad: f64| rad.to_degrees();
    let expected = [-1.0, 2.0, 60.0, degrees(0.2), degrees(0.1), degrees(0.3)];
    assert_close(&pose(&head).unwrap(), &expected);
}

#[test]
fn packets_are_six_little_endian_doubles_in_pose_order() {
    let head = sample(true, [-35.5, 12.25, 640.0], [-0.25, 0.5, 0.0]);
    let bytes = packet(&head).unwrap();
    assert_eq!(bytes.len(), PACKET_SIZE);
    assert_eq!(decode(&bytes), pose(&head).unwrap());
}

#[test]
fn a_sample_without_a_face_has_no_packet() {
    let lost = sample(false, [10.0, 20.0, 600.0], [0.1, -0.2, 0.3]);
    assert_eq!((pose(&lost), packet(&lost)), (None, None));
}

fn receiver() -> UdpSocket {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket
}

fn received(socket: &UdpSocket) -> Vec<u8> {
    let mut buffer = [0u8; 128];
    let size = socket.recv(&mut buffer).unwrap();
    buffer[..size].to_vec()
}

#[test]
fn the_udp_output_wants_head_pose_and_sends_only_valid_samples() {
    run(async {
        let service = PrpService::new(options("ET5-TEST"), fixed_clock());
        let demand = service.stream_demand();
        assert_eq!(demand.wanted(), []);
        let socket = receiver();
        service.send_opentrack_udp(socket.local_addr().unwrap()).unwrap();
        assert_eq!(demand.wanted(), [Stream::Image]);

        let first = sample(true, [10.0, 20.0, 600.0], [0.1, -0.2, 0.3]);
        service.hub().publish(&first);
        assert_eq!(received(&socket), packet(&first).unwrap());

        let lost = sample(false, [0.0; 3], [0.0; 3]);
        let next = sample(true, [-5.0, 0.0, 580.0], [0.0, 0.05, 0.0]);
        service.hub().publish(&lost);
        service.hub().publish(&next);
        assert_eq!(received(&socket), packet(&next).unwrap(), "the lost sample was sent");

        socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        assert!(socket.recv(&mut [0u8; 128]).is_err(), "an extra packet arrived");
    });
}
