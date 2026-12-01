//! Pure USB HID framing (no USB access; always compiled so it is unit-tested).
//!
//! The brick enumerates as a HID device (vendor 0x0694, product 0x0005) whose IN and OUT
//! reports are 1024 bytes (`USB_CMD_IN_REP_SIZE` / `USB_CMD_OUT_REP_SIZE` in c_com.h).
//! The Communication Developer Kit does not mention a report ID; the device uses
//! unnumbered reports, so with hidapi every write is prefixed by report ID `0x00`
//! (hidapi strips it) and reads return the 1024 data bytes without a report ID.
//! A packet is zero-padded to a full report; packets longer than one report are split
//! over several reports and the receiver uses the size prefix to know where it ends.
//!
//! UNTESTED on real hardware: report-ID handling per OS, multi-report packets.

/// Data bytes per HID report.
pub const REPORT_SIZE: usize = 1024;
/// Report ID byte that hidapi expects in front of each written report.
pub const REPORT_ID: u8 = 0x00;

/// Split a packet into hidapi write buffers (`REPORT_ID` + 1024 bytes, zero padded).
pub fn packet_to_reports(packet: &[u8]) -> Vec<Vec<u8>> {
    packet
        .chunks(REPORT_SIZE)
        .map(|chunk| {
            let mut report = vec![0u8; REPORT_SIZE + 1];
            report[0] = REPORT_ID;
            report[1..1 + chunk.len()].copy_from_slice(chunk);
            report
        })
        .collect()
}

/// Number of bytes of the packet that starts in `first_report` (size prefix + 2).
pub fn packet_len(first_report: &[u8]) -> Option<usize> {
    if first_report.len() < 2 {
        None
    } else {
        Some(u16::from_le_bytes([first_report[0], first_report[1]]) as usize + 2)
    }
}

/// Joins received reports into one packet.
#[derive(Debug, Default)]
pub struct ReportAssembler {
    data: Vec<u8>,
    expected: Option<usize>,
}

impl ReportAssembler {
    /// Start empty.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one received report (data bytes, no report ID). Returns the packet once complete.
    pub fn push(&mut self, report: &[u8]) -> Option<Vec<u8>> {
        self.data.extend_from_slice(report);
        if self.expected.is_none() {
            self.expected = packet_len(&self.data);
        }
        match self.expected {
            Some(n) if self.data.len() >= n => {
                let mut packet = std::mem::take(&mut self.data);
                packet.truncate(n);
                self.expected = None;
                Some(packet)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_packet_is_one_padded_report() {
        let r = packet_to_reports(&[0x06, 0x00, 1, 0, 0x01, 0x9B, b'a', 0]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].len(), 1025);
        assert_eq!(&r[0][..9], &[0, 0x06, 0x00, 1, 0, 0x01, 0x9B, b'a', 0]);
        assert!(r[0][9..].iter().all(|&b| b == 0));
    }

    #[test]
    fn large_packet_spans_reports_and_reassembles() {
        let mut packet = vec![0u8; 1500];
        packet[..2].copy_from_slice(&1498u16.to_le_bytes());
        for (i, b) in packet.iter_mut().enumerate().skip(2) {
            *b = i as u8;
        }
        let reports = packet_to_reports(&packet);
        assert_eq!(reports.len(), 2);
        let mut a = ReportAssembler::new();
        assert_eq!(a.push(&reports[0][1..]), None);
        assert_eq!(a.push(&reports[1][1..]).unwrap(), packet);
    }

    #[test]
    fn padding_is_trimmed_from_replies() {
        let mut report = vec![0u8; REPORT_SIZE];
        report[..8].copy_from_slice(&[0x06, 0x00, 5, 0, 0x03, 0x92, 0x00, 0x02]);
        let mut a = ReportAssembler::new();
        assert_eq!(
            a.push(&report).unwrap(),
            vec![0x06, 0x00, 5, 0, 0x03, 0x92, 0x00, 0x02]
        );
    }
}
