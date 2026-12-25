//! Opus, the usual way to pack voices and music.

use opusic_sys as o;

pub const RATE: u32 = 48_000;
/// Samples of one packet: 20 ms.
pub const PACK: usize = 960;

pub struct Encoder { st: *mut o::OpusEncoder, ch: usize }
unsafe impl Send for Encoder {}
impl Encoder {
    /// For a voice (one channel), or for whatever a computer plays (two channels).
    pub fn new(voice: bool, kbps: u32) -> Option<Encoder> {
        let ch = if voice { 1 } else { 2 };
        let mut e = 0;
        let st = unsafe { o::opus_encoder_create(RATE as i32, ch, if voice { o::OPUS_APPLICATION_VOIP } else { o::OPUS_APPLICATION_AUDIO }, &mut e) };
        if st.is_null() || e != 0 { return None; }
        let s = Encoder { st, ch: ch as usize };
        s.set(o::OPUS_SET_BITRATE_REQUEST, kbps as i32 * 1000);
        s.set(o::OPUS_SET_COMPLEXITY_REQUEST, 9);
        s.set(o::OPUS_SET_SIGNAL_REQUEST, if voice { o::OPUS_SIGNAL_VOICE } else { o::OPUS_SIGNAL_MUSIC });
        s.set(o::OPUS_SET_INBAND_FEC_REQUEST, voice as i32);
        s.set(o::OPUS_SET_PACKET_LOSS_PERC_REQUEST, if voice { 8 } else { 0 });
        Some(s)
    }
    fn set(&self, what: i32, to: i32) { unsafe { o::opus_encoder_ctl(self.st, what, to); } }
    /// Tells how much gets lost on the way, so that packets carry more or less of the one before.
    pub fn loss(&self, percent: u32) { self.set(o::OPUS_SET_PACKET_LOSS_PERC_REQUEST, percent.clamp(3, 30) as i32); }
    pub fn pack(&mut self, pcm: &[f32]) -> Option<Vec<u8>> {
        let mut out = vec![0u8; 1275];
        let n = unsafe { o::opus_encode_float(self.st, pcm.as_ptr(), (pcm.len() / self.ch) as i32, out.as_mut_ptr(), out.len() as i32) };
        (n > 0).then(|| { out.truncate(n as usize); out })
    }
}
impl Drop for Encoder { fn drop(&mut self) { unsafe { o::opus_encoder_destroy(self.st) } } }

pub struct Decoder { st: *mut o::OpusDecoder, ch: usize }
unsafe impl Send for Decoder {}
impl Decoder {
    pub fn new(ch: usize) -> Option<Decoder> {
        let mut e = 0;
        let st = unsafe { o::opus_decoder_create(RATE as i32, ch as i32, &mut e) };
        (!st.is_null() && e == 0).then_some(Decoder { st, ch })
    }
    fn run(&mut self, d: Option<&[u8]>, fec: bool, out: &mut Vec<f32>) -> bool {
        let at = out.len();
        out.resize(at + PACK * self.ch, 0.0);
        let (p, n) = d.map_or((std::ptr::null(), 0), |d| (d.as_ptr(), d.len() as i32));
        let got = unsafe { o::opus_decode_float(self.st, p, n, out[at..].as_mut_ptr(), PACK as i32, fec as i32) };
        if got < 0 { out[at..].fill(0.0); return false; }
        out.truncate(at + got as usize * self.ch);
        true
    }
    pub fn unpack(&mut self, d: &[u8], out: &mut Vec<f32>) -> bool { self.run(Some(d), false, out) }
    /// The packet before `next`, from the copy that `next` carries of it.
    pub fn rescue(&mut self, next: &[u8], out: &mut Vec<f32>) -> bool { self.run(Some(next), true, out) }
    /// Makes up 20 ms that continue what was heard.
    pub fn guess(&mut self, out: &mut Vec<f32>) -> bool { self.run(None, false, out) }
}
impl Drop for Decoder { fn drop(&mut self) { unsafe { o::opus_decoder_destroy(self.st) } } }
