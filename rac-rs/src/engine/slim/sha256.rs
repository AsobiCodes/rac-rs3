//! SHA-256 (FIPS 180-4), for `--rz-sum`.
#[rustfmt::skip]
const K: [u32; 64] = [
	0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
	0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
	0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
	0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
pub struct Sha256([u32; 8]);
impl Default for Sha256 {
	fn default() -> Self { Self([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]) }
}
impl Sha256 {
	fn block(&mut self, b: &[u8]) {
		let mut w = [0u32; 64];
		for (w, b) in w.iter_mut().zip(b.as_chunks::<4>().0) { *w = u32::from_be_bytes(*b) }
		for i in 16..64 {
			let (a, b) = (w[i - 15], w[i - 2]);
			w[i] = w[i - 16].wrapping_add(a.rotate_right(7) ^ a.rotate_right(18) ^ a >> 3).wrapping_add(w[i - 7]).wrapping_add(b.rotate_right(17) ^ b.rotate_right(19) ^ b >> 10);
		}
		let mut s = self.0;
		for i in 0..64 {
			let e = s[4];
			let t = s[7].wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25)).wrapping_add(e & s[5] ^ !e & s[6]).wrapping_add(K[i]).wrapping_add(w[i]);
			let a = s[0];
			let u = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add(a & s[1] ^ a & s[2] ^ s[1] & s[2]);
			s = [t.wrapping_add(u), a, s[1], s[2], s[3].wrapping_add(t), e, s[5], s[6]];
		}
		for (a, b) in self.0.iter_mut().zip(s) { *a = a.wrapping_add(b) }
	}
	/// The whole in one call.
	pub fn update(&mut self, d: &[u8]) {
		let (whole, rest) = d.as_chunks::<64>();
		for b in whole { self.block(b) }
		let mut end = rest.to_vec();
		end.push(0x80);
		while end.len() % 64 != 56 { end.push(0) }
		end.extend((d.len() as u64 * 8).to_be_bytes());
		for b in end.as_chunks::<64>().0 { self.block(b) }
	}
	pub fn end(self) -> [u8; 32] {
		let mut o = [0; 32];
		for (o, w) in o.as_chunks_mut::<4>().0.iter_mut().zip(self.0) { *o = w.to_be_bytes() }
		o
	}
}
