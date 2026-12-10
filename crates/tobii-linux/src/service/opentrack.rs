//! Head pose as opentrack's "UDP over network" output, for programs that read that protocol.
//!
//! Each packet is six little-endian f64: x, y, z in centimetres, then yaw, pitch and roll in
//! degrees, the layout opentrack's proto-udp sends. Values follow opentrack's Tobii tracker
//! (tracker-tobii/tobii.cpp), which turns the Stream Engine head pose this service also
//! produces into opentrack's axes: x and yaw change sign, the rest keep it. Only valid
//! samples are sent; a receiver treats silence as a lost face.

use std::io;
use std::net::{SocketAddr, UdpSocket};

use tobii_headpose::pipeline::HeadPoseSample;

pub const PACKET_SIZE: usize = 48;

const MM_TO_CM: f64 = 0.1;

/// The opentrack pose of a sample, in packet order, or `None` for a sample without a face.
pub fn pose(sample: &HeadPoseSample) -> Option<[f64; 6]> {
    if !sample.valid {
        return None;
    }
    let [x, y, z] = sample.position_mm.map(|mm| f64::from(mm) * MM_TO_CM);
    let [pitch, yaw, roll] = sample.rotation_rad.map(|rad| f64::from(rad).to_degrees());
    Some([-x, y, z, -yaw, pitch, roll])
}

pub fn packet(sample: &HeadPoseSample) -> Option<[u8; PACKET_SIZE]> {
    let pose = pose(sample)?;
    let mut bytes = [0u8; PACKET_SIZE];
    for (chunk, value) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(pose) {
        *chunk = value.to_le_bytes();
    }
    Some(bytes)
}

/// A socket that sends each valid sample to one opentrack receiver.
#[derive(Debug)]
pub struct OpentrackSender {
    socket: UdpSocket,
    target: SocketAddr,
}

impl OpentrackSender {
    pub fn new(target: SocketAddr) -> io::Result<Self> {
        let local: SocketAddr = if target.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
        let socket = UdpSocket::bind(local)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, target })
    }

    /// Sends the sample if it has a face. A receiver that is not listening yet, or a full
    /// socket buffer, loses that packet only.
    pub fn send(&self, sample: &HeadPoseSample) {
        let Some(packet) = packet(sample) else { return };
        if let Err(error) = self.socket.send_to(&packet, self.target)
            && error.kind() != io::ErrorKind::WouldBlock
            && error.kind() != io::ErrorKind::ConnectionRefused
        {
            log::debug!("opentrack packet to {} not sent: {error}", self.target);
        }
    }
}
