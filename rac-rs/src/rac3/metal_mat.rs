//! [PC] [b19 M] R&C3's metal surfaces (parity P3, R&C2's metal_materials.rs way): the original level textures that get the engine's
//! metal look (`Pack::metal_textures`; engine viewer/metalfx.rs) while the Metal row is on (opt_rows_fx.rs; Off by default as R&C1 /
//! R&C2). Identity = engine `metalfx::texture_hash` of the decoded texture (RGB + size). Picked by eye per level from the contact
//! sheets from the ignored test `metal_sheet_dump`. The table only names the decoded RGB identities.
//! The private B19 native and PS2 comparisons and the B58 sheet indices live outside the pack.

const P: u8 = rac_engine::pack::METAL_POLISHED;
#[allow(dead_code)]
const M: u8 = rac_engine::pack::METAL_MIRROR;
const B: u8 = rac_engine::pack::METAL_BRUSHED;
const D: u8 = rac_engine::pack::METAL_PAINTED;

/// B19 covers 1, 17, 18, 20 and 22. B58 adds PAL panel, vent, pipe and trim
/// textures selected from terrain.
/// B78 adds vents, pipes and panels, excluding the L14 channel and mixed
/// lamp textures. Includes placed meshes after stripping face metadata.
/// See b78/{material,placed}_changes.tsv. Sorted by RGB identity.
pub static METAL_TEXTURES: &[(u64, u8)] = &[
	(0x0021e16d32310afd, B), (0x003752ad5ae9cf29, D), (0x00ded46b2f35d40d, D), (0x010ca4613b1acd79, P),
	(0x01170db5c1df3265, B), (0x012075fc14eaa04a, D), (0x012dfc10c9777c88, D), (0x0135266c1f5acbb2, D),
	(0x016265f931651f0e, B), (0x018d6eab053365f4, D), (0x01d75310fca873ac, D), (0x01d7a6081576936e, D),
	(0x01ef1c1586472bdc, B), (0x0200f0bd9d15d26b, B), (0x0218435a1d40287a, B), (0x0273a26d732e6afa, D),
	(0x029ac880dd234654, D), (0x029c15b124224ad9, D), (0x02f05c1eccd21d6a, B), (0x030db588e4277da9, D),
	(0x0328dd0058863c8b, D), (0x0334d21298679803, B), (0x0343c89dfe3ccb78, B), (0x035fe6c6b0d3e54a, D),
	(0x03897b74ad86968c, D), (0x039e205f29e1a6cf, D), (0x03b00264645ef384, B), (0x03e47d23d1bc3471, D),
	(0x04059c8b5ced7dab, P), (0x0453919afc67c708, D), (0x046ada3fe11c2c68, B), (0x047eaf5136669251, D),
	(0x04ab68103712880a, B), (0x04b31db2c6ee169b, D), (0x0582a5f85a5ac42c, D), (0x058a86fb847dbbe6, B),
	(0x0590b3222729ff65, D), (0x059260f700d67045, B), (0x061519870b41f5c5, D), (0x06265b46b36b6fc6, B),
	(0x063fae9483d4348e, B), (0x067709505eb37c57, D), (0x06968a4dc37e8788, D), (0x071efaf5a5b1facb, B),
	(0x07644704a865f3c2, B), (0x07e2cf5f7d44e546, B), (0x07ed0eff942a7b3e, D), (0x0854a112deb58897, P),
	(0x085b64650e3a7502, B), (0x085f2cf2d7723633, D), (0x08befe8426efaf3c, B), (0x08ea0ffa6c5be5e2, D),
	(0x090a5a2f2ec3554f, D), (0x0940af87f27e9d69, D), (0x0959fe7ee82e5f1b, D), (0x0a2c72e7cf054aab, D),
	(0x0a38dfcd5656b6a7, B), (0x0a7fc6542b7d394c, D), (0x0a9ce30672a4f6db, D), (0x0abeb37175414e46, D),
	(0x0ad571cf145146d2, D), (0x0ad78e876d87188b, D), (0x0ae3e8027c9ae38a, B), (0x0aff956b717775ed, D),
	(0x0b0f03719648f601, B), (0x0b709ace314aa2b8, B), (0x0b8fd7ffc53646e5, B), (0x0bb1b23ea40f7d3a, B),
	(0x0be223fe0cc3c429, D), (0x0be55d0c754de7e2, B), (0x0bf0651fc5c2f30c, B), (0x0c0df8b582935f3f, B),
	(0x0c44b5b84c45b915, D), (0x0c52ccc631b255b2, B), (0x0c746166eecf27b2, D), (0x0c9c03f7cd8b1c7b, D),
	(0x0ca2e74c11f134fb, B), (0x0ca78a758930bd14, B), (0x0d1947f5da3b1e32, D), (0x0d6f2be8d2486433, B),
	(0x0d8d3bd04575a067, D), (0x0da813ed73ec9833, B), (0x0dbc7903cbe6ffba, D), (0x0dd6ab9aa2f1535d, D),
	(0x0ddcd8b6d030b4b4, B), (0x0df980768e2c7ef7, D), (0x0e03d19e400fa14c, D), (0x0e0661305f26e54d, D),
	(0x0e429ac84a1a016f, B), (0x0e46de776b8ca630, D), (0x0ead5ce1ce07c6df, D), (0x0ecc3bd85c1cd01a, B),
	(0x0ed2295370c7a1ce, B), (0x0f29a3dfc90e309f, D), (0x0f2a21aee4420900, D), (0x0f370d0da8e94045, B),
	(0x0f4d4d4336b6cabe, D), (0x0f66a3630b0b55c4, D), (0x0f6bea560d0e3a45, D), (0x0f8d0d8edac07a1c, B),
	(0x0fecf4adb6d8fea6, B), (0x100ca39b347e41ac, D), (0x104d52f20e438ea3, B), (0x105b31618ef62785, B),
	(0x10744254a4c2b173, B), (0x109bf44cf723fec7, P), (0x10a401b0fe5d5f1c, B), (0x10b2c8592c4ed0b1, B),
	(0x10ec682ed6772b7d, B), (0x11086ee41a3fde1b, B), (0x112a2b8dfe648a6b, D), (0x1140f220b8abc433, D),
	(0x1166d83dae166f8f, B), (0x116baacf33361341, B), (0x1183ef8ab6e00681, D), (0x11b94c9e7b99c072, B),
	(0x11da5c9e13dc9c78, B), (0x11e0709b5880b915, B), (0x12263d2233a77d9c, D), (0x1279fcaa300f1805, D),
	(0x12b2b2a20962e3cf, D), (0x12dd755ddea1c9fd, D), (0x12ff38aaae038e95, D), (0x130bcc02f7ab4fe5, D),
	(0x130ca61025de0dd9, B), (0x1336e15dabf01048, D), (0x13736e8196dc9c6b, B), (0x13b0be9dff427435, B),
	(0x13c5e2643509d8db, B), (0x13c5fe715bd3e67b, B), (0x13efe674da9b9f26, D), (0x13fac4873df8c859, D),
	(0x14345d07b457fdd6, D), (0x1435f06f82cab789, D), (0x144de331be9d5a70, B), (0x14848f03e170f7ec, B),
	(0x1492961d602269d5, B), (0x14b2752f1839f7ca, D), (0x14f8c0969a00963a, D), (0x1500caec121317b0, B),
	(0x15369fa82be4ce83, B), (0x153d105174a0bdb8, B), (0x159e85b2943d3866, D), (0x15c392d83bacf678, B),
	(0x15ca9735850239ff, D), (0x15dd25770b62e617, B), (0x15e847b6e0f50759, D), (0x16023e6de86093fe, B),
	(0x1603adc5c50ea279, D), (0x1639fd5b9525b101, B), (0x163e7a3cd699aa0c, D), (0x167c1edf763af3ec, B),
	(0x16a88015351684c9, B), (0x16d85a1b66c5777f, D), (0x16f2396d18905f6d, D), (0x16f2c2ab3ad982ba, B),
	(0x16fe7cbf8bda66f9, B), (0x171f4c6b05781db1, D), (0x17a09c41df484be5, D), (0x17de168475393bbe, B),
	(0x17ee38c22e0238be, D), (0x184d374991ac08f9, D), (0x19180322c8436a82, D), (0x19539d545fe0b6e2, B),
	(0x195e4679641179f6, D), (0x19888aa2e35e825c, P), (0x199f30ec132de069, B), (0x19c6eaf4294cd8c7, D),
	(0x19e9bef3e14b4ea3, B), (0x19ea75c244a915a2, D), (0x1a35994e204081d0, D), (0x1a64db218470fd86, B),
	(0x1a679592a477cd37, B), (0x1a6efb891a482be1, B), (0x1a73ad4019ec5b34, P), (0x1a7ec73d32f54b2a, D),
	(0x1aa4f26cef99d8c9, B), (0x1ad080f46381291d, D), (0x1b0b4febdc6d0e64, B), (0x1b461e0c81b46d08, B),
	(0x1b9d417175d8e240, B), (0x1ba090d2e8813426, D), (0x1baacdffdb96adf2, B), (0x1be25591f0b56600, D),
	(0x1bf870759d8a831f, D), (0x1c256ce19ab44261, B), (0x1c2eefd1160657d0, D), (0x1c3a6cbfe5d12f02, B),
	(0x1c66e2ae818df163, D), (0x1c7821d3f8b237db, B), (0x1c787afe6bebacda, B), (0x1c78c13e678a8694, D),
	(0x1c90e6a7849f4951, D), (0x1cab0cff5270bf1f, D), (0x1d1b9eace24e2123, B), (0x1d48a06b22a3d3c0, B),
	(0x1d7cea4e05b381ca, D), (0x1d8828e092e183b1, D), (0x1d9c410756d1d463, B), (0x1d9eef7f8ef475c4, B),
	(0x1dece4fa2366481a, D), (0x1e1943e34e1c8730, D), (0x1e30a521ef338d24, D), (0x1e34aa7feb57ecd8, D),
	(0x1e50276b419bca8e, D), (0x1e85fbce14d15dc4, B), (0x1e94f3b08ac89361, B), (0x1eceeecb8d38a203, D),
	(0x1ede559e4e60e9f1, D), (0x1ee2d70d0bd3ffcf, P), (0x1ef6e7e196111e9f, D), (0x1f401eaff818ab3d, D),
	(0x1f40e1045ce19c4f, B), (0x1f7501a95ded1645, B), (0x1f8e95dd7614de53, B), (0x1fc0c081636021c4, D),
	(0x1fc5b63735a31335, B), (0x202bf38742773407, B), (0x2039c758d2e26c8b, B), (0x2046475230dba4f1, D),
	(0x2050d892c9c68065, D), (0x2055b6f33870bf19, D), (0x20ad834802af22af, D), (0x20e665376db5cb91, D),
	(0x2139fb53079abe44, D), (0x22065ba0d4cae97c, D), (0x226979fbde2df1ef, B), (0x227944f9c329f976, B),
	(0x22b798bc53773148, B), (0x22bd94be3c3b78d9, D), (0x22d0737afff0d1ae, D), (0x22dc255f35bc58fc, B),
	(0x231e4aa1ab0bd3db, D), (0x2327762d9d098291, D), (0x2330fbe81c6abb94, B), (0x233876847c3df58c, B),
	(0x233de796eca26909, D), (0x23a770e8ffb8c7f3, B), (0x23af20a95a2983d3, P), (0x23c01d0027eb13b0, D),
	(0x2457062030b392a8, B), (0x249235004f6f09ad, B), (0x24cad967822190d1, B), (0x24f0c8a3ebd2f24d, D),
	(0x250560d452bc63b6, D), (0x25296f51cdfa4fe3, B), (0x25d3e9c483f22a54, B), (0x25d9c1be491dbac2, B),
	(0x25df77dbe481994d, B), (0x25e0f397c59c0087, D), (0x25fc47030885e47d, B), (0x2610a6b89ea3a3de, D),
	(0x2681dec667b0e674, D), (0x26b339ab81b323c8, B), (0x26ba080a60647918, D), (0x2700eaaa7b412c90, D),
	(0x272dc037d6d88221, D), (0x277e0560a3bb5b97, D), (0x27a5ce457d66d84e, D), (0x27bd93ea14aadb28, B),
	(0x27e3607283c48900, D), (0x27e9747c482f9906, D), (0x27f04944a3d8fc4e, B), (0x27f6b3a5589c877a, D),
	(0x27fb18a0f045ff11, B), (0x280bd19635a5c51e, D), (0x2832a5852e66eb81, P), (0x283383d470d37e61, B),
	(0x287e51e8bc1f2f31, D), (0x28924e8f4d7691d6, B), (0x28cf81d7f3a166fe, B), (0x28d3612e4aaec7a3, D),
	(0x28d3b70494192b77, B), (0x28d4b061a47b1b05, D), (0x28da0069db1afc66, D), (0x291f589cd1b3601b, D),
	(0x292fbfa58d23e9d3, B), (0x293a9b2f0e88aca0, D), (0x2942b1124d3b6a51, D), (0x29abd16efd474b09, B),
	(0x29d5456aa0f418df, B), (0x29e0ee8ddd71a34f, D), (0x2a507726efa5f5ae, D), (0x2a5a80c240281b65, B),
	(0x2a8d3f5f383a7c98, D), (0x2ad949077dd72e12, D), (0x2b0f6a80fed49501, D), (0x2b7430c3959df545, D),
	(0x2b9cbd3cea9d5b21, D), (0x2bbce512a90c7eef, B), (0x2bfd6617d0dfd61b, D), (0x2bfec43d8777420d, D),
	(0x2c38df0933d5fbb3, B), (0x2c42bc8ca8947842, D), (0x2c589aea49d72a9c, D), (0x2c74fbfe99230d65, B),
	(0x2c96a5244a7d4214, B), (0x2c9b8d6b1672b8cc, B), (0x2d1dc692d05b9b9a, B), (0x2d34ffc0bd1b0b13, B),
	(0x2d57e0158c341710, B), (0x2d5bc76ed4f20e09, D), (0x2d6931ca35eac038, D), (0x2d6d27fd8ceb2c77, D),
	(0x2d7c5a8f611b3355, P), (0x2d87a854261f0fa2, D), (0x2d954aa588fdbe16, D), (0x2dd62773cc099dde, D),
	(0x2df703e2d2af8786, B), (0x2e09cefc404e453f, D), (0x2eb3b7ecdc7ff874, B), (0x2ed97ebeb1bbbec6, D),
	(0x2eda15d01470d705, D), (0x2f250383b14480dd, D), (0x2f3e8b75f585a84c, D), (0x2f53331741511d21, B),
	(0x2f74d9a851a6b8e6, B), (0x2f9c954fae94777f, D), (0x2fa2bc6ca00cd098, D), (0x2fa5311221de6578, B),
	(0x30238a527ab902b4, D), (0x3041ecce6da987bc, D), (0x3042c76740092ac3, D), (0x30587286a63f3008, D),
	(0x305b31d0c906d857, B), (0x30658ef292313359, D), (0x307975703ac26c9e, D), (0x3089c28817f9d3aa, D),
	(0x30cc4dad0c64925b, D), (0x30e04c5ca770bdca, D), (0x310b94a4a118e12f, D), (0x312d0c104ba57f56, B),
	(0x31778e19b93c9595, D), (0x3180fc20b84beaf4, D), (0x319ea7c3ef458ebc, D), (0x31dee80e5d121f30, D),
	(0x321cc76116297e6f, D), (0x3232fccb49edd8ef, D), (0x32532e9b42c2dee3, D), (0x325d49577fb83b37, B),
	(0x327a54fd3f6fc91b, D), (0x32965c407482a652, D), (0x32cfa6b8df92e66b, B), (0x331c836d0fa1f93a, B),
	(0x3362d984a17e0212, B), (0x337df9fa80bad228, B), (0x33ae62f15771e96f, B), (0x342a2a6e81e9317e, B),
	(0x345ace7e651473d6, D), (0x345b2612f7874d43, D), (0x346751261f1197c8, B), (0x34c2139b707acc2c, D),
	(0x34c659894e53bad5, D), (0x350964aab55fc540, D), (0x350b359010707d3b, D), (0x351210b9a39fb1bd, D),
	(0x3530a9312728636a, B), (0x355193b05576f616, B), (0x356677ee2d1611bb, D), (0x35bb0f35121e1db6, D),
	(0x35c33a264002e6fe, D), (0x3630bc42d213f05e, B), (0x363436179d70f0f8, B), (0x3655541361aa1ccb, D),
	(0x36c2c04e254754da, D), (0x37108a47639e1d6e, B), (0x3725885553d16464, D), (0x373472dd91189643, D),
	(0x37870e70833a4729, B), (0x3792392ab07313cd, D), (0x379d221f24b5ebda, D), (0x37ca20a9d129b306, B),
	(0x37d241e57937b337, D), (0x37dd57bed9dae5b6, B), (0x37fb343eb9489a77, D), (0x38070e064f1631b9, B),
	(0x382ad3484b8417c8, D), (0x38452f10f52416bd, D), (0x38564911571e6c64, B), (0x38ac85c789fdbd79, D),
	(0x3942206d41044a19, D), (0x3964a259d36a9190, B), (0x396e48eee9da7461, D), (0x39a1903978efd5e5, D),
	(0x39f89a5908a7c3fe, B), (0x39f99e7da1aba465, D), (0x3a21a6683d115dbf, D), (0x3a473f5c42ce53b5, B),
	(0x3a5a321b7a7a229e, D), (0x3ad08d47754fce18, D), (0x3afeb0bff6328b80, D), (0x3b1fe11f313e721b, P),
	(0x3b3b09dce5d27d10, B), (0x3bd7db20a88279c5, D), (0x3c0561fe705c0039, D), (0x3c1269648c169aef, B),
	(0x3c33927dbba2defc, B), (0x3c4e1e182f364cc3, B), (0x3c69ff20f5437beb, B), (0x3c7349c7279c79db, D),
	(0x3c75a0288ca8ac79, B), (0x3c904b1fc13688ad, D), (0x3cc48ab9b0e3b971, B), (0x3d00abf72e1c439c, B),
	(0x3d099f01b4bef299, D), (0x3d1244943c1a6eb6, D), (0x3d2c2592b22f3860, B), (0x3d6a79db4250f5b3, B),
	(0x3da7c9bde72413a3, D), (0x3dc142888b5af079, B), (0x3dfbf07999284786, D), (0x3e111395e70daad1, B),
	(0x3e1b98e57ac18f4f, D), (0x3e802a0bd3850b67, B), (0x3e81500c3a2c5df6, B), (0x3e9b80426392f47e, D),
	(0x3eb22dd6ad5d7c76, D), (0x3f0069ca1d43a261, B), (0x3f1e91b364678691, D), (0x3f20d52e45d94ba6, B),
	(0x3f7d35bd82444f50, D), (0x3fa46a6e96695409, B), (0x3fe9d500f7018bce, D), (0x400ada95b3a78e95, D),
	(0x403bf8ecaf8aa465, B), (0x40520864f6c0af7f, D), (0x40ede056cc19938b, B), (0x40fa2c4f0457a7e2, D),
	(0x41648e1c61040230, B), (0x4181b1cc1bb1f5fc, D), (0x41b50c2480c849e0, D), (0x41d2bf6b864b6741, B),
	(0x41e4a28141248fad, D), (0x41f28e62f88d572a, B), (0x4260d57b0bc150e3, B), (0x426e364d15c20114, B),
	(0x42772b2b654beb9f, B), (0x427af39f9e35b9cb, B), (0x428d02a86baafa3f, D), (0x42abaadcf50b54f4, D),
	(0x42f20a3bcb3d6bbf, D), (0x4316c851f163dd35, P), (0x431cd8c10dd24bdb, D), (0x437a61c982528393, D),
	(0x43e8405ba237977a, B), (0x43f62a4fd09e09db, B), (0x4425249620e97c7c, B), (0x44354f5be0650ea7, B),
	(0x445e6fe2d2a5efd2, B), (0x44921a6d0012ab56, B), (0x4495b41f909517a8, B), (0x44e2fb2d3ba811cc, D),
	(0x452e71fc8de0fac3, B), (0x45a70c04efc04697, D), (0x45d8d7796bfe5a2b, D), (0x45e581c273aaed96, B),
	(0x465372ffb0aeb779, P), (0x466734d970cf11aa, B), (0x467e595e8a8e4759, B), (0x469013f89b9b21c5, B),
	(0x4695e652831b2302, D), (0x46c7e0f97a794f2d, D), (0x46c8229c07719881, D), (0x4715673c51418c5d, P),
	(0x482e818b57da3ae4, D), (0x483fdd910856a22f, D), (0x486e00ff59292ab2, B), (0x489ea5caaa0f8921, B),
	(0x48b2988580ebfcb7, D), (0x48beb551f301aff1, D), (0x48c57be06434ae63, D), (0x490a08fb76bd7268, D),
	(0x494fd5aef138c2f9, D), (0x497c1fe091973132, B), (0x498ad3a68bf75d7d, D), (0x49c20dd63a6fa2d5, D),
	(0x49dfcf172e91043a, B), (0x4add80ccd51dfb2c, D), (0x4b04951300216b13, D), (0x4b1e2e5d0f701513, D),
	(0x4b1ec3872028f1e1, B), (0x4b2379ce094d91f4, D), (0x4b3a889d3e383436, D), (0x4b4ab39ff7f4d0cc, B),
	(0x4b71e42d33ed540d, D), (0x4b8eb8407b5e4413, D), (0x4b8f6a0192535d89, D), (0x4b91535961ee310f, B),
	(0x4c0989940b6625fd, B), (0x4c1626c1fe7a6686, B), (0x4c4335e54cf29612, D), (0x4c4a4c2098bfe55c, B),
	(0x4c4d6653c70c1080, B), (0x4c7a4e3b9cac1225, D), (0x4ca284e689baaf08, B), (0x4cfd072107b0b1f2, D),
	(0x4cff2928c61ead90, D), (0x4d39551058d0f5a5, D), (0x4d3dd456c09bf486, B), (0x4d4fca3a413b6455, D),
	(0x4d5de37f54a64414, D), (0x4d88e34a42aeb6ba, D), (0x4dbf0e038ca91281, D), (0x4e062fab29b0b789, D),
	(0x4e41a26f86b2f2ac, B), (0x4e9fac8f2a202cbd, B), (0x4f29c736cd110925, B), (0x4f4c43ffe24a6a3b, D),
	(0x4f5085a476104445, B), (0x4f805ccae5a26934, B), (0x4f99ba0e42d8de80, D), (0x50205e15da52c829, D),
	(0x504234f778acb2ad, D), (0x50a32367f1b252c5, P), (0x50c39824373d7e5c, D), (0x50f1f206474178b8, D),
	(0x50f294696a66245e, D), (0x513cf020b66246ff, D), (0x514576e998d698cc, D), (0x516bb273bc2cadf9, B),
	(0x51787c02ec808eb8, D), (0x51b4f4f93cb84563, B), (0x51eced96f82cb7a9, B), (0x51fa3727cdff477b, D),
	(0x51fd77c566bebdc1, B), (0x521b9ec74058f60f, B), (0x531bfb2776d4ca77, B), (0x5341c4b007b56e78, B),
	(0x53a5c755f6f169ae, B), (0x53d212b10437fc65, D), (0x53ebc91be5b0610c, D), (0x544960390382a2da, B),
	(0x544f528b9064d64f, B), (0x54575ab31f65e663, D), (0x547bc8f7a6599919, B), (0x54ac308448739351, B),
	(0x54ce72b863baad44, D), (0x54df097c4cfbfa7b, D), (0x54e8ed40f8dd54ab, B), (0x551b9770672d8c94, D),
	(0x55c4f3c63efad1a1, B), (0x55c77e6fa047adaf, D), (0x562fca987e6d8564, B), (0x567c05b3f3899955, B),
	(0x567f2e94addac955, B), (0x56f7d92d98347dd9, P), (0x5701b7f86f8d6545, D), (0x57340e6313c3be86, D),
	(0x575a86ec7b1f3350, D), (0x57709c7db36e4b5b, B), (0x577f0ade925a9435, B), (0x57f8c095888a68fa, B),
	(0x582b3020f6610227, D), (0x582d3da71af70647, D), (0x5854f1476383a1bc, D), (0x5881fef8f4818ea6, D),
	(0x5887306d51eb658f, D), (0x58a2904e946f3292, B), (0x58a91c8c2fde2031, D), (0x58c0dd297ed95d7a, D),
	(0x58c5e8cfaccbe7a2, B), (0x58d78a62a051dd08, D), (0x58dedc6706ffa25b, B), (0x58fa85cdef40ade7, D),
	(0x59081742bebaa55b, D), (0x59330821618501bd, D), (0x595d3a48cc4e082e, D), (0x596cfc451ba0d78c, B),
	(0x5a254b9dccd26fe5, B), (0x5a43d1f340c3571d, D), (0x5a556dd502505131, D), (0x5a87484a2e2672e2, D),
	(0x5a8adf03e8ad47b7, D), (0x5a96ef49d47a8f85, D), (0x5a9eb8e1272347ae, B), (0x5aa7e9412cad0234, B),
	(0x5abe91482ed0ba67, B), (0x5b33cb7566dde3ee, B), (0x5b5355afebfadc02, B), (0x5b53fcb200ed5abc, D),
	(0x5b79971cdebd06dd, D), (0x5b79e6a4379c0e47, B), (0x5bdb294b607f2f84, D), (0x5c5290d61e15b2c5, B),
	(0x5c5de5decbf63687, D), (0x5c63017c2905c205, B), (0x5c6787f949ad66e4, D), (0x5caff3f00717362a, B),
	(0x5d099a69cf97b8e5, B), (0x5d192b74cd18d120, D), (0x5d9d7f899e970c2c, D), (0x5dc9faefd40f697c, P),
	(0x5dd497df5c0c1e11, D), (0x5e158c42e16029ee, B), (0x5e1746d6abe43214, B), (0x5e5c6440903c48dc, D),
	(0x5e672ba18e4a3a5d, D), (0x5eab503e0d9b09df, D), (0x5ebe18fa6ff455d9, D), (0x5ed2d6157ab90d69, B),
	(0x5ef3095cef4ffbe0, B), (0x5f7e3f046cf4de6e, D), (0x5fc188e2316667d7, B), (0x5fe441180da5dcec, B),
	(0x6020088ac78ff3b3, D), (0x602bb04a240306c1, D), (0x6075fc6bc03c7210, B), (0x6081c2c68c3693fa, B),
	(0x6097fbe6c5285237, P), (0x60c6ee821e5a93ba, D), (0x60cae2c93167253c, D), (0x60fd6243c9d55f30, D),
	(0x610662a92f2fd61b, D), (0x610a8d89281d7a62, B), (0x6120eed65e4911fa, B), (0x6137b72d417df734, D),
	(0x6149325e6d11130b, B), (0x6162b19e6e3e03e9, D), (0x6184addb70cade98, D), (0x61a8d8f12b6c3d51, D),
	(0x61ee1fcfe476ce77, B), (0x61f51fc249c80372, B), (0x6237ad9e00d00422, D), (0x6262ac93614787c5, B),
	(0x628458e0ef9a8a26, D), (0x62a90331b3e000f3, B), (0x62e31bf36223dba6, B), (0x62ecf416e7340e2b, D),
	(0x6344a69c307abe7b, B), (0x6367c610b047c4ed, D), (0x63b6a20f44893b47, B), (0x63cb7261ba95c87c, D),
	(0x63e52bc509eeb195, B), (0x63f840b0e81bf074, B), (0x644f517d52eb442d, B), (0x652199c54887e849, B),
	(0x65b8227b1f245bc5, B), (0x65bb364c0bc3ca87, D), (0x65bc1b62dc3bc56a, B), (0x65de36d8be544b4a, D),
	(0x65e91fb04239c345, B), (0x6619b757b59dbdb6, B), (0x666980774e53c533, D), (0x6672504306b955be, B),
	(0x6672df8ff4e218f9, B), (0x6679f067ec2a33c6, B), (0x669ba04ecf0000d6, D), (0x66c5b956632ee6fa, B),
	(0x66cbd0c6ae934823, D), (0x67462edcf6b0e9c2, B), (0x6750003746ed15fa, D), (0x67bbd2f7f36e88b1, B),
	(0x67c1cd910d4ece40, B), (0x67c63641402c3ab8, B), (0x67dbe01dbb5ad33a, D), (0x67e2701a71be28de, B),
	(0x682813b2d38de8d1, B), (0x6850ccdb82fc84a3, D), (0x6855dd999900b5ac, D), (0x6855ff8aedbfa4e7, D),
	(0x68b16f97fb784520, B), (0x6932ac805b286b92, D), (0x695c9224c94eec75, P), (0x696326337dcedd4c, D),
	(0x6970337e9580adba, D), (0x6981c4b572a2fc75, D), (0x698795df1b72e44c, D), (0x69937c53553bb058, B),
	(0x69e83bf55dea7546, D), (0x6a341bab60e9cdc0, B), (0x6a3b5dccfec2b4a1, D), (0x6a541044fa4ac92f, B),
	(0x6a59727766c2165f, D), (0x6a714157ede8a706, B), (0x6ae93cba139d5a3b, D), (0x6af2afbe4629d7f9, B),
	(0x6b52ca7293fa9f80, D), (0x6b551f11fb91dd89, D), (0x6b680f620618ede0, D), (0x6b9714bd80e52a7f, D),
	(0x6bb4f683e45098ea, B), (0x6be5e7d4ec6c33ca, D), (0x6c2b38e03a9545e4, B), (0x6c88acf26c0c817d, D),
	(0x6c9938038e5d92ee, D), (0x6ced5f20952bf052, B), (0x6d07828449c359b4, D), (0x6d7406973b35a6b6, D),
	(0x6db1222735f23909, D), (0x6dbba157d9286393, D), (0x6dd7a838ad249c29, D), (0x6dfa2c69b682062b, B),
	(0x6e11758e52966d68, B), (0x6e233e5f32aac49f, B), (0x6e5564d3041dc4b8, D), (0x6f2960648cc7134e, D),
	(0x6f409027e6eb009b, D), (0x6f6b6552f4516ecb, B), (0x6f7fbd2bf19977ce, D), (0x6fddac0a6f35e630, D),
	(0x6ff3ec5ebda3fdd8, D), (0x7013a57488df6dba, D), (0x7014f925fe6c0838, D), (0x7029e6724be59ba0, B),
	(0x7046e5dd7950651d, B), (0x706493c6255cdc85, D), (0x70dce0ac6986b078, B), (0x70e31af2ef818877, B),
	(0x70f2cee85237ceb7, D), (0x7152e62fe7499587, D), (0x715b76ead7f1dfb4, B), (0x71bc44b6df8f896c, B),
	(0x71bf80e31cb33954, D), (0x71ce7bbcfefe6a2a, D), (0x720c6025e4805570, D), (0x72798b5d28aa1927, B),
	(0x72decadfc3f16b60, D), (0x730954dcef77fd24, D), (0x730ec867e16deae4, D), (0x73620a42eb32d463, D),
	(0x73727649845e30ee, B), (0x73a5889e0ae46d07, D), (0x73ba2ee18f202d51, D), (0x73fec892f4985b68, B),
	(0x73ff5f6d25c1cfed, D), (0x7421d6094e122a89, D), (0x7422a27b6185f2ca, D), (0x74d1400d40b20b39, B),
	(0x757cb82e9edc2803, B), (0x769ddc773ea0619b, D), (0x76e2121135ed8e8c, D), (0x76e6449621200097, B),
	(0x771e906b48d015fe, B), (0x77c0e379b439162b, B), (0x77c2be2b5dea193f, B), (0x7810d3edf8927dd2, B),
	(0x7820d75599b0004d, D), (0x787e95f439179a95, D), (0x7895f75271f57f20, B), (0x78c244319be92b84, B),
	(0x78ca27a088aa8176, B), (0x7967bbd0a8d9dd88, B), (0x79f01fb27a6cd830, B), (0x7a0f07f542446167, D),
	(0x7a11790dbdef1e78, D), (0x7a64e17084fe1197, D), (0x7a7a8d14db589843, D), (0x7a90bc932af54fd7, D),
	(0x7aa1f346d96ce749, B), (0x7ab9ae3f3d377ae0, B), (0x7ac86e8ac9ad86a1, D), (0x7aef984d233d962e, B),
	(0x7af092e7e9e17087, P), (0x7af5d0f5904e65cc, D), (0x7b06a1213f41a251, D), (0x7b33fb02d387feb2, D),
	(0x7b7243ceca355628, D), (0x7b8158328d57d2d2, B), (0x7bf3181a3a7404ac, D), (0x7bf6ec4d589b2ba8, D),
	(0x7c165b255b1c1411, B), (0x7c2578ec36f90d47, B), (0x7c63258cf142b694, D), (0x7cc27fd38bc144c4, D),
	(0x7cc744fcc100d61c, D), (0x7ced6d11f0a4e0c4, D), (0x7d2a63caf35d73f4, D), (0x7d2ae232e08287f1, B),
	(0x7d47acd8a19c3db1, B), (0x7d4e824dd5eee82f, D), (0x7d5f7d69dbb4402c, P), (0x7d6ae08621dfd408, D),
	(0x7d853e8196e35b47, D), (0x7df2a0db4364bd21, B), (0x7df5d5ca52a88e68, B), (0x7e2a807d68220e5a, B),
	(0x7e7a743375e97237, D), (0x7ea23f175a9714f7, D), (0x7eb130c6696bad06, D), (0x7eb52c8441981baf, D),
	(0x7ec3dd258e6aab3c, B), (0x7ee2237f1c576bfa, B), (0x7f188716ee4ca255, B), (0x7f37885d0ad4df13, P),
	(0x7f686f7f511f2c74, D), (0x7f6968e70f0124a7, B), (0x7f6f27f9372f07c3, B), (0x80448ed2ed08aa70, D),
	(0x80ce723f8fab007a, D), (0x80d3b9ddb9329681, B), (0x80d7c9fec052d232, B), (0x80f3c00efdfc278d, D),
	(0x811e9bc35be72df2, B), (0x813c5164d70bd16e, B), (0x814ecb352eb513ee, D), (0x815e6ba5cb15bfcf, B),
	(0x819b615e95e65366, D), (0x81a65f337b56fc55, D), (0x81ce4286f818689d, D), (0x821b0751289ec4dd, D),
	(0x8238ec200e80d861, D), (0x8240f76aaec68e5b, D), (0x82887549fc57c83e, D), (0x8297dd6d176a2de7, B),
	(0x82abd2ee8f2d9582, D), (0x82c08a7424064c6e, D), (0x82fdb85d34af18bf, D), (0x83277386a69eabce, D),
	(0x83437cde2ef87a2e, B), (0x83617cb185c1cc6f, D), (0x83c7f86cbf135f57, D), (0x83e7fd6b45391436, B),
	(0x84254ae82e3c6de9, B), (0x8445060c5edaccaf, B), (0x846034a0b25844de, D), (0x8492548e85980cb2, B),
	(0x84cef24804bd0210, D), (0x84d02202070bacab, D), (0x84e3de6252723528, D), (0x84fc4195738897e6, D),
	(0x8574144868b286da, B), (0x85b61ff0b3faaafc, B), (0x85ca3ab79899001f, D), (0x8603a0b8c5921707, B),
	(0x8604c924313d0055, D), (0x86099c10e9ff079d, D), (0x860a6315d41b65a4, D), (0x866cc87a96cf02dd, B),
	(0x86796206c106c3f5, D), (0x868a19eef55ce2e2, B), (0x86a6aa3c0287481d, D), (0x86b4e79f46b52fa1, D),
	(0x86f0be05e44fd39d, D), (0x8703d7e804d81d98, D), (0x87052f46edaf9d82, D), (0x8708f6aa4cd646bb, D),
	(0x8709b874107f2801, D), (0x8724cc6703d9ca34, B), (0x8738aefb4cd9511e, B), (0x874c68d753dd96e8, D),
	(0x878d9257c6840b00, D), (0x87b1379c5791dd4d, D), (0x87b215db552e83d8, D), (0x87b3a62036b514d1, B),
	(0x87edbe47365f4d81, D), (0x88106b7d14ac76c6, B), (0x8818e4e26e80bf35, B), (0x88287a9e033569ad, B),
	(0x88561d972737829b, B), (0x88575d1519e2befe, D), (0x885ab29d1ccee71b, B), (0x885ed00d777ad669, D),
	(0x88b206c6d3e8a662, D), (0x88c60a11007f4697, D), (0x88db619ee02aa0a7, D), (0x891e722794150c09, B),
	(0x893e18402c0518b7, B), (0x895a18c3c84c23b2, D), (0x89660bf4c0628b9a, D), (0x898aa6c110f38447, B),
	(0x89a9cab515f08212, B), (0x89dfb18e766453a4, B), (0x89fbd59b1c323e8e, B), (0x8a28c29c8cd10a20, B),
	(0x8a2b2834b7f49439, D), (0x8a2b572b54488698, B), (0x8a30274af9a1f5b3, D), (0x8a49be7178509e22, D),
	(0x8a56e4f1b015c23d, D), (0x8a99f3c11d75c402, B), (0x8af49ba7d0a0a1b5, D), (0x8b0abe9857f41816, D),
	(0x8b24cc9dd53be6a0, D), (0x8b2eac916d93237d, B), (0x8b33f9e0b2c7a3b0, D), (0x8b6532063c5aa42a, B),
	(0x8b6a2051e686f3a9, D), (0x8b778c2ca69aec2d, D), (0x8bb7c7e10b05c5dc, D), (0x8bd9fecd0d64a699, D),
	(0x8bf8d5a6ed026108, D), (0x8c0ffe180c0bf567, B), (0x8c3bae5c569de565, B), (0x8cca78c2f2bee14b, B),
	(0x8ccd86ac311df0d3, B), (0x8d0ced125f94be68, B), (0x8d1243607215af65, B), (0x8d2f5ff4a6b3ac77, B),
	(0x8d45037b81283f67, D), (0x8d63a4a3251d9a6b, D), (0x8d883b4c658d4365, B), (0x8d9c3ea6a5bef820, B),
	(0x8d9f6ff3c0786c56, D), (0x8e09167a3e0d6d7a, B), (0x8e2bccaef40ddbed, D), (0x8e34bc432edc85a9, D),
	(0x8e6369c12576957f, B), (0x8e71e4108dec582f, D), (0x8e8fdba6497993ae, D), (0x8e99fa8c3b0773c5, D),
	(0x8eb214637c75b078, B), (0x8ef149003a483b7e, D), (0x8efea2edbcae6843, B), (0x8f04f59dd1b0ca2b, D),
	(0x8f151cb3175a25c1, B), (0x8f1c1cdba043cf89, D), (0x8f30388aa643407c, B), (0x8f4d158a2ac30ca0, D),
	(0x8f6448004862135b, D), (0x8fa1b511a8dea6b4, D), (0x8fa27a9596ba7a8d, D), (0x8fadb2fd7a16823c, D),
	(0x8fbef3e05e5fa312, D), (0x8fdf780c6371245c, D), (0x8fef6bd736e7dd1a, B), (0x900afb6fc43b88e0, D),
	(0x901b379585fb6f96, D), (0x90280f8531942877, B), (0x9075f637c4d70492, B), (0x90833f91f709026d, D),
	(0x90af2714625196b0, D), (0x90f5dda23f81d6a5, B), (0x91123f7034407501, D), (0x9144e878be90dee9, D),
	(0x9159811ec01ec0bd, D), (0x915d1fafc2cab81a, B), (0x9178b4cfd108ed55, D), (0x918bb352463e24d9, D),
	(0x9196c6540bd00e0d, B), (0x91eae61b72e86d25, B), (0x920f0af4fc5cfc6e, D), (0x9219713f31e8cecf, D),
	(0x922b17ce870b0280, B), (0x922cd9fea25cbc3d, D), (0x923cbd07e4fa9ee0, B), (0x927ade8dee508185, B),
	(0x928a5552a94d92a2, B), (0x92c10ca45be65bda, B), (0x92f502931ad29f04, D), (0x9313f4a35cd0f02a, D),
	(0x936713b41c9118ee, D), (0x939dd94abfb24fb2, B), (0x93e11528ee8e8aae, D), (0x93f330ba1036e161, B),
	(0x941942592d94b4b6, B), (0x941c02fa09510807, D), (0x9452a2cecfcc5f59, D), (0x94680fe08a4e4400, B),
	(0x948895c4b41c31e4, D), (0x94c268ab660c4408, B), (0x94d7759125a48e79, P), (0x94ed0c553785122b, B),
	(0x94fd703e9ccdf245, D), (0x951122871da471e0, B), (0x95693bac189b09d4, D), (0x9569cffae3aac160, D),
	(0x957fe244648fcdfe, D), (0x95e27daa77a4ee70, D), (0x9661746634544d94, B), (0x96ca761b329321de, D),
	(0x96fef28a1a82b8e1, B), (0x977046bb2f0fa56e, D), (0x9779990715ca55cd, B), (0x9793061cd46a4941, D),
	(0x97ad483d77539084, D), (0x97ae2fb7ed4d1455, D), (0x97daa9c69f3cea95, D), (0x980eb6a85d72c978, B),
	(0x983824a04c893ca6, B), (0x985ceb766d209e68, B), (0x989e5ff60609e11a, D), (0x98b8568711cf8ea8, D),
	(0x98ba3aff89aee9b6, B), (0x98c90ab6eb7e921a, D), (0x98cd80218147656c, D), (0x98fdb6144a97fb5e, D),
	(0x993ad9ec922713ba, D), (0x993c4dadf856eb86, D), (0x9945a89e2f3af5d9, D), (0x9978699c1342388b, D),
	(0x99869535e735e995, D), (0x998f230dc7605c1d, B), (0x99916fd2dad0449c, D), (0x99bb571f9fc46a6e, D),
	(0x99c190eee5fc7898, B), (0x99de07fa3bd25983, D), (0x99f075be6a215273, D), (0x9a32854d7252dfc1, D),
	(0x9a4298b1b16f0365, D), (0x9a4f8c5098c4f401, D), (0x9a64cac1ce58617f, D), (0x9a69b8890571534f, B),
	(0x9a732ce7ee917767, B), (0x9a8fb4c1e96c9cbd, B), (0x9a93fa6597f8b8e8, D), (0x9a9c8a8467ef6003, D),
	(0x9aeca0c1e9ab2590, B), (0x9b0417136f88038f, B), (0x9b1005f44bdb2ad6, B), (0x9b2f28b6ab678ca7, B),
	(0x9b43c80145bb2ac4, B), (0x9b520cf235c5df06, D), (0x9b5e9ae7391b4232, D), (0x9b6056adf91744d0, D),
	(0x9b899f8893c32c09, B), (0x9ba83c7b9e161d41, D), (0x9bcdee7f764856ac, B), (0x9c3396adb5e0a356, D),
	(0x9c5f61c8c32ff24a, D), (0x9cde727e7a09fa6c, D), (0x9ceb8e9997fa69ac, D), (0x9cf133f9caa0d17f, D),
	(0x9cfc737d5bda9a0a, D), (0x9cffa612c4ed1572, D), (0x9d06c7de725c98eb, D), (0x9d07bc6fabe67ffd, B),
	(0x9d1a7f404092a756, B), (0x9d1ba4d47c6e49e9, D), (0x9d27ad96b35baef0, D), (0x9d41b829cf5d9805, B),
	(0x9d5db238c92ea896, D), (0x9d678ba30cfa069d, D), (0x9d739cd63e63cb80, B), (0x9d744b69caff2667, B),
	(0x9d771687d29a09c1, D), (0x9da13e4280394199, B), (0x9dba1b22bb304037, P), (0x9dd368aff79d3e0c, D),
	(0x9e4cdbd6581d6e3d, D), (0x9e926bf31b3275f4, B), (0x9e9ed533bf506193, D), (0x9f23f3a83ed0bb99, D),
	(0x9f6f54dd34bbe994, B), (0x9f939955d05ef074, D), (0x9fe348ea1d7217b8, B), (0x9ff30a4dcf0bf1e1, D),
	(0x9ff8eb46141fdab3, B), (0xa007d7b4cd401a02, B), (0xa027060e8737f440, D), (0xa02be1be68a07baa, D),
	(0xa05497b18e1ecc97, D), (0xa075329c8151f696, B), (0xa0ffd1d3c4f0c85f, D), (0xa1629a95b22a665c, B),
	(0xa17823eabb58cecf, B), (0xa17c5cf56af800ba, B), (0xa1a9dc078303044a, B), (0xa1dbb4db196d963e, B),
	(0xa1f2630589f61e82, D), (0xa23f8def7bccd692, B), (0xa289fa13d701623b, B), (0xa2ae93abb467c1ac, P),
	(0xa2b27d658f991483, B), (0xa33f6592506753c5, B), (0xa37be00dd73cf623, D), (0xa3999053c4818690, D),
	(0xa3a74479dea492e9, D), (0xa3be3213c2922872, B), (0xa3ca763f9a5aa63f, D), (0xa4018511a7d81eeb, D),
	(0xa421403dc47e5d8b, B), (0xa4553d48ef98f384, D), (0xa4783cde263c051c, D), (0xa48295346545fa64, D),
	(0xa49483c0a37bb48e, D), (0xa4ab16d22747f5d2, D), (0xa4b5ccaffce64e5b, D), (0xa4bb19a3015b5f7f, D),
	(0xa4d77d45e6c38459, D), (0xa4dffb23ca351571, D), (0xa4e5a85ceaf66321, D), (0xa4fd95d4270d3014, D),
	(0xa505d9e6f2d1faf8, B), (0xa540c7dc9ed31a6d, B), (0xa55a3841a597967b, P), (0xa55c1e1e17b8c00f, D),
	(0xa56466960a098ad2, B), (0xa574a40a5c61163b, D), (0xa57cf2c3beecea38, B), (0xa58554d8c0039135, D),
	(0xa59cd6c860d26d96, D), (0xa61cb3f799488e0f, D), (0xa66c913ab91283ca, B), (0xa686e6e9e8e95ee9, B),
	(0xa686fa64b95736d5, B), (0xa6f66edc8dd74fb5, D), (0xa7765d3fd7a76aea, B), (0xa7785ceee5e1ed46, D),
	(0xa791233d53a2f6c9, D), (0xa7b77e84203e00e8, B), (0xa7c89139f88342fe, B), (0xa8af92376d2c8d01, D),
	(0xa8ba2a8dd7037dda, D), (0xa8d3a6ed616ef0dd, B), (0xa901cd2c8a9b2a18, D), (0xa925c597eebac79d, P),
	(0xa934c82f48dd4915, D), (0xa93edefd40b99f61, D), (0xa94ca89312769eb6, B), (0xa988b92503a5a9c1, D),
	(0xa9d0dcc5236253c6, D), (0xaa243df83b7175de, D), (0xaa3c27fbe595c2ee, D), (0xaa474d1ca813f63d, D),
	(0xaa7613382aab548a, B), (0xaa78cb5044565afb, D), (0xaa928ae89e551ad4, D), (0xaaa853fc753d6746, D),
	(0xaaa8bf5392d8e73c, D), (0xaaa8cae1620169e7, B), (0xaab9855052a3c32f, B), (0xaac7d56f1b60bd1d, B),
	(0xaafe3f5f99bf0819, B), (0xab0eee67842122d1, D), (0xab0f4056e33df753, D), (0xab3c63e774289164, D),
	(0xab63e58b2937d1e8, B), (0xabe12c7737b7f46d, D), (0xac2d0ada60af6d06, D), (0xac48de214bbf5fc8, D),
	(0xac918c3d3b3f79f0, B), (0xad12592a0ef0a410, D), (0xad203966a8cbc085, D), (0xad3cf1a92f87ddaf, D),
	(0xad4da60dca9451b9, D), (0xad6bfb5ee676684b, B), (0xadac226843884aaa, B), (0xadd19855aa383baf, D),
	(0xade0d94573946a00, B), (0xaef3ade0d4d5b8dc, D), (0xaf25206c681d6565, D), (0xaf345d7b954a2042, B),
	(0xaf50894903443540, D), (0xaf84e8315432f98d, D), (0xafc30aabc34610a3, D), (0xafe8cb2d0f1fdc14, D),
	(0xaff1d654a831c4d8, B), (0xaff83b19ebc1d887, B), (0xb014dba243e6ebe8, B), (0xb0166e6ecfbdfcbc, B),
	(0xb07abc75c8ca5d8b, B), (0xb0abaafc39449167, D), (0xb0dc38e666d9308d, B), (0xb0efff26713ae397, D),
	(0xb0f1d7030885994e, B), (0xb102ae6b5b11c5ad, B), (0xb12331fd6be8b5f9, D), (0xb14851aefe96a134, D),
	(0xb208ca5198b8c899, B), (0xb2303cc7da4e64e2, D), (0xb23f4103933186ea, D), (0xb24b6051fdd1d3eb, P),
	(0xb2542d2249cdac3d, B), (0xb2acd5aacdc91fbe, B), (0xb2bacf7c33944f50, P), (0xb2d383d710fc79c7, B),
	(0xb30cabbaad8b298b, B), (0xb32920352aa1cf60, B), (0xb3599e176730596b, D), (0xb380a9b74ab1a998, D),
	(0xb38a0431668dd05f, D), (0xb3aa3c3589403bc5, B), (0xb3c65c05937f4a0c, D), (0xb41b2ebf2862c653, B),
	(0xb44ff718b3c9f448, B), (0xb4b7541984324cb1, B), (0xb4d37a525549bb71, B), (0xb50ee6280061cd74, B),
	(0xb510a56f87016d94, D), (0xb520e81d90ea5d56, D), (0xb52c789ed13ed564, B), (0xb56b01c87c2d8e15, B),
	(0xb57ea4e22d8fe142, D), (0xb5a36dc2bed8467e, B), (0xb5df9566292fcdaa, D), (0xb600d7f706ec27cf, D),
	(0xb626426cca063708, B), (0xb6941e86e2356134, D), (0xb6bd8fabb1f9f700, B), (0xb6c2775296a5ecc7, D),
	(0xb6ca883790385090, D), (0xb6d06977544f658c, D), (0xb6f9946251c6e74a, B), (0xb71c855082b90cef, B),
	(0xb743a6fd466746b8, D), (0xb74420fdb74fcfe3, D), (0xb764fc0c57c48423, B), (0xb7b0b231cc9c46e6, D),
	(0xb7b1c88dca8c34cb, D), (0xb7d2496f36294528, D), (0xb7f7ee0aa292f44f, D), (0xb7f9afbada7fb6eb, D),
	(0xb80896f0b0ab866f, B), (0xb85d957569cadbe4, B), (0xb88e72e8ccc1195f, D), (0xb8a981fc04ce4f9f, B),
	(0xb8b32b640f984f19, B), (0xb8c7026071d7d205, B), (0xb8cb8fb12cb8a13b, D), (0xb8f4242e5fbbf6d2, D),
	(0xb902a9eff77a4857, B), (0xb9424706f5afe2a2, D), (0xb94baa687950bc8f, D), (0xb99f0650b80aedd9, B),
	(0xb9a384a5c26da8a0, D), (0xb9df69aa33df000d, B), (0xb9ed831a335324f1, B), (0xba59a358af17231c, B),
	(0xba59e6cdf83289d4, D), (0xba79f241155017f3, D), (0xba87a962fbfb412f, D), (0xba91ea1c88e0df16, B),
	(0xbad69660b80965d3, D), (0xbb0cec2fce2ee642, B), (0xbb93d1e8a89db724, D), (0xbb9991975bd19236, B),
	(0xbbb4ecea9da6b6b8, D), (0xbbce5df9ef84b1a1, D), (0xbbe79d56e5748669, D), (0xbc253b167d0738f4, B),
	(0xbca81b6ba1a5a2a6, D), (0xbcc99221e9f2b67b, D), (0xbcf7607e6bdc6ec1, B), (0xbd28a81f9e22f5d2, B),
	(0xbd49a65352bcbb96, D), (0xbd66d9c505827e7f, D), (0xbdad605a1b66c00d, D), (0xbe5f76913c9008b4, B),
	(0xbe74d1a3c9785449, D), (0xbe9308bc992c7f18, D), (0xbe9cc9020556fb84, D), (0xbec43a6a0be7522b, D),
	(0xbeea46f9d6096509, D), (0xbef237643a715c51, B), (0xbef47e01e94330a6, D), (0xbf24bb9b0938732e, D),
	(0xbf6eb59bdfdea6aa, D), (0xbf82eda138cfb2e0, D), (0xbfb6686d4d73bf09, D), (0xbfcb9ba831e9c2d1, D),
	(0xc0110f1371237e7f, D), (0xc08d30f234e3f4f8, B), (0xc0a5fd74973ac07a, D), (0xc0b75dae02aec88b, D),
	(0xc0f20657e01c3465, D), (0xc0f58c03c90c20d1, B), (0xc141cd1bf0bf1ede, D), (0xc153f31fde363841, B),
	(0xc177fc1caaafa050, B), (0xc1ab0dfb08044e69, B), (0xc1c3fec616016d1d, D), (0xc1db738a81933277, B),
	(0xc1f4fdf64ca2ff60, B), (0xc20884b55c842e06, D), (0xc20a4e285c0143ad, B), (0xc23ccf5bf8d02fae, B),
	(0xc24752543cd91279, B), (0xc25c400cbbb91d6f, D), (0xc266677d4319d05e, D), (0xc274e8465c5555b6, D),
	(0xc28521c324958295, D), (0xc320b0db5191acf2, D), (0xc32445f7c5fe8ab6, D), (0xc36dcecb0242fd54, B),
	(0xc3bfea0d2e0023a1, D), (0xc42e47e81dc295f8, B), (0xc434d3c47ef878e3, B), (0xc50a3728016a8712, B),
	(0xc50a3c1d8f9f4657, D), (0xc52dcd8d762320b5, D), (0xc533b6507a523c7c, D), (0xc5424688bec27f54, D),
	(0xc580ff1ba07f13c5, D), (0xc596da9d1f870535, B), (0xc598f2700378a6f9, D), (0xc5ae0150881059f2, D),
	(0xc5c42df93deb6372, D), (0xc5c8d6b17e43a422, D), (0xc5e60c2385754ae2, B), (0xc64bcbdcff850b83, D),
	(0xc660529f401e3174, B), (0xc674629aea7d0935, B), (0xc69baada8c622c42, B), (0xc6b9cfa53feeed8e, D),
	(0xc6d78d02b702198d, D), (0xc73d82357a8972f0, D), (0xc756790f782340ab, D), (0xc7603f2b82f45960, D),
	(0xc7aa1f6d96650c30, B), (0xc7ab61a063697ab0, B), (0xc7bf185f17dd8598, B), (0xc7d3c865fc174e94, D),
	(0xc7d500a0d8178fd6, B), (0xc7e1e7d73fd0a443, D), (0xc8075de70f19abd4, B), (0xc842b886882e8925, D),
	(0xc8807f7e8c12681b, B), (0xc8aa05b782845001, D), (0xc8bb02bb66fdf021, B), (0xc8d458c2a9553c9c, D),
	(0xc8eaf5ab2ca89143, D), (0xc909d35780219463, D), (0xc90e3a0f195ee5ca, B), (0xc9161395b4c16615, D),
	(0xc91f3876df70b6fd, B), (0xc9266f16e53ef72b, B), (0xc96291fd4f3ce35a, B), (0xc9940d6190102e3c, B),
	(0xc9aadd1b2e81854e, B), (0xc9f95a82614a6bb6, D), (0xca0df6703b7d76ff, D), (0xca3359106ad2b2eb, D),
	(0xca4aec5116971bbd, B), (0xca4dcc3868d62953, B), (0xca6b4c1682c958c1, B), (0xca9650712997a62b, D),
	(0xcac1b557466c76f4, B), (0xcae63b17fe77b13b, D), (0xcaf40611903e13b7, D), (0xcaf95fbea2191489, B),
	(0xcb0ccb240a28f2fa, D), (0xcb1b3755d378df81, B), (0xcb3cb7a6dd91f61b, B), (0xcb641fcee9306ede, B),
	(0xcb6bd970332a5fe9, B), (0xcb86754e830a2052, D), (0xcb9c5aa54133fd78, D), (0xcbfb771a226e34c2, D),
	(0xcc090385fdd8764d, D), (0xcc55575743e3467e, D), (0xccb389b242f9a7df, B), (0xcce34cc4bb6bb995, B),
	(0xcce507cb790dfa12, B), (0xcd4316bd903e0dde, D), (0xcd665ce3a0af364b, B), (0xcd7659c889c62860, D),
	(0xcdbba33d0a7998ca, B), (0xcdc23ee232c9317b, B), (0xce10174f6a14cc50, D), (0xce85eb3e4928e193, D),
	(0xce9014ac6ac684d4, D), (0xce910d9a6fb8731b, D), (0xce9fb69d3ff81d66, B), (0xcec0956ee9d4ccd7, D),
	(0xceebb4c254e4498f, B), (0xcf142d4636c128ca, D), (0xcf6c80b90cdf0b4a, B), (0xcf7204fef3bc9603, D),
	(0xcfcdd0cc74ecf12e, D), (0xd06cf191b7ce83e7, B), (0xd07b814597b3fa78, D), (0xd0e3091de44973d1, D),
	(0xd12a96b68d5f5e10, D), (0xd1471dc51d656e10, D), (0xd2067c2d735caf24, D), (0xd22884b3524ca708, D),
	(0xd22fe4c437190815, B), (0xd2340819679bfa4b, P), (0xd2425fa1ea92d60f, D), (0xd2745b0104e16874, D),
	(0xd28a406e92c41abc, B), (0xd298b1d4b16961de, D), (0xd2aef11e510e31dc, B), (0xd2d68e8c8a4a390d, D),
	(0xd2e2d63a47af3190, D), (0xd31567dbcf474dc0, B), (0xd31a20a3605f1e52, B), (0xd38eaf9db8ed658a, D),
	(0xd3a0eccf0fcdba99, B), (0xd3a67114a4a055ba, D), (0xd459b3961f7c80a9, D), (0xd4640441a5998b20, B),
	(0xd47ee65091dc25de, D), (0xd4a4e4896361a6eb, D), (0xd4d35c4cfbb17a0f, B), (0xd4d8d162bce4adea, D),
	(0xd4dec9704156093f, B), (0xd4fa92422549a2ac, D), (0xd4fee21b7998cdb3, B), (0xd54f94c80463aa1b, B),
	(0xd569c2ddc7e2add3, B), (0xd56b0623c9606760, D), (0xd58620577e348d41, D), (0xd5986af7d3d88ea7, D),
	(0xd5ad003a4bab40e6, B), (0xd5aeb4247a089546, B), (0xd5f05a3c4a4d0f6c, D), (0xd5f0fce991a369ce, D),
	(0xd6586cd79bb4f4bf, B), (0xd6a2cefd30f8b88f, B), (0xd6bb7c9653fde77e, B), (0xd6dcd5ceaeed4353, D),
	(0xd6e694183cd5a992, B), (0xd6f62a3e2558f9ad, B), (0xd6fdf555adf2d48f, B), (0xd7508f647440f0db, D),
	(0xd75bb1681b16f285, D), (0xd782cf5612cbb130, D), (0xd78d188c5fdc386c, D), (0xd79edccdefb7bdc2, D),
	(0xd79fe9d59b5a2894, B), (0xd7a3b0a745c174a0, D), (0xd7af02bf8f6e279d, B), (0xd7b0efc67ec2daea, D),
	(0xd7f582361fb5d5a6, D), (0xd801c2b6db557c9f, B), (0xd8036e2e14f6de31, B), (0xd875479fa3129072, B),
	(0xd887f8be22cff675, D), (0xd88b19bfdaaceecb, D), (0xd8bc81defdd4fb8f, D), (0xd8e7974b173b7cdb, D),
	(0xd93e018c481146cc, P), (0xd95f6d99fbc92f39, P), (0xd96625d0c37a4b6f, D), (0xd9ec539fa86f64f7, B),
	(0xd9eebe1b97bb35fd, D), (0xda0783c64bc9da44, B), (0xda297ff886d79c96, B), (0xda4954bc39102d22, B),
	(0xda66b95d459910fa, B), (0xdb4b88d931248c65, B), (0xdb56a4a23bd421c7, D), (0xdb9e28cda319e636, D),
	(0xdbcce50c8ab09c08, B), (0xdbdfb982c0a4d18f, D), (0xdc3eeec9f093c4cb, D), (0xdc4d4be0b0a8fd3a, B),
	(0xdc66e6db34dbea08, D), (0xdc6b45a5674aa152, D), (0xdc90cc53ea28b6ed, D), (0xdcb41fcd2f0da8e1, B),
	(0xdcbc1ff7a86c4b8d, B), (0xdcfe4d232a97acf5, D), (0xdd9241aaa5a7c110, B), (0xdd9a3193fd5e159a, D),
	(0xdda26ad603a60458, D), (0xddb89746c7e45b67, B), (0xddbbd0cd15dbafd5, D), (0xddd09928f57ef5f9, B),
	(0xddeb917c68fa5c1f, D), (0xde20b664d002eacf, D), (0xde9574c6c7263b2f, D), (0xdeb8d2be39ec6f1d, D),
	(0xdec0833b57721e93, D), (0xdeea757746ebe9d9, B), (0xdf1e0abd3a09604a, B), (0xdf2542fcc116698c, D),
	(0xdf48006787aed925, B), (0xdf935171c1b39500, D), (0xdf9451b1b93c90a0, B), (0xdfa4b588e279a8ce, D),
	(0xdfac9dcdf2848c8b, D), (0xdfe3b6b46d489f26, D), (0xe03dde8faf40d2ec, D), (0xe09a909b9b2db62e, B),
	(0xe0f3f1f4a2514a3f, B), (0xe11cfbfed8f6d491, B), (0xe16d14421819fbe0, D), (0xe1780ba21c3ee0a9, D),
	(0xe18d0cb25581a671, B), (0xe1bdf05e501fdc28, B), (0xe1de04168378f609, B), (0xe1ee442735e1768e, D),
	(0xe22f568120bcfab2, B), (0xe259743f156b988d, D), (0xe2c29b55196562b4, B), (0xe2f3992a63be90cf, D),
	(0xe3174c41605fa730, D), (0xe32c653452f48b7d, B), (0xe3524122d5b6e791, D), (0xe36654edc60fdab0, B),
	(0xe3c374bd03647c88, D), (0xe3dedc811f1b0396, B), (0xe3f93b49692dd764, D), (0xe3fe5653b6c6e3fd, B),
	(0xe433fe1b0c34a043, P), (0xe446c9cdc50e8cd1, D), (0xe45098d44c9ed388, D), (0xe4714fa2ddb2ab6b, B),
	(0xe4f1a6e83c7f7f6e, B), (0xe52277e2265d61a1, D), (0xe53409b3af38672d, D), (0xe5ae938ed60dd616, D),
	(0xe5b04817e1dd7b71, B), (0xe5b2fc808a4fb9a4, D), (0xe5b70646449f7d20, D), (0xe5c32f288f31a8d9, D),
	(0xe5d82615546b0304, B), (0xe5f58e3426ff6218, D), (0xe5fbaf9bc251aa86, D), (0xe6b02c9da64faf47, B),
	(0xe6dedff9b5f513af, D), (0xe6f79fa6eb942eb6, B), (0xe71819e329a4b55c, D), (0xe719c2824be50eed, B),
	(0xe73beeebfc6cac0a, D), (0xe766fb138ef1e923, D), (0xe78e18b006432fe5, D), (0xe78ec254d08014a9, D),
	(0xe7aa4b3603a2656e, D), (0xe7cad9a6f69bf5fc, D), (0xe8967e42edd408f3, D), (0xe899e24ec18f0e5d, D),
	(0xe8ba5079fe2c37eb, B), (0xe8c0369d81a8728d, B), (0xe8ce3074adf61a54, B), (0xe8ed0ac65c550222, D),
	(0xe947ae9553129c87, D), (0xe94b0296cdc37650, B), (0xe98320fb4602ebb5, D), (0xe993d2d4d1bc8000, B),
	(0xe996b5a49fda724d, B), (0xe9dba920d244dfec, D), (0xea02ea86da92b215, D), (0xea0c8fe325afd9ba, B),
	(0xeaa154ce7abca66a, D), (0xeaa9fd6f649db6e5, B), (0xeb7b316b120b67df, D), (0xebf14245be39be5d, B),
	(0xec2951bbfc17b153, B), (0xec4f9376203675ca, B), (0xec50bde9cf7d004e, D), (0xec7ac00c315d4111, D),
	(0xed000e180d320c82, D), (0xed0c260aff8050c7, D), (0xed0cd8629e7b9000, D), (0xed3b4a328e2471e2, B),
	(0xed44d20c15610357, B), (0xed4b88184e07fb82, D), (0xed4c6562f755442c, D), (0xed83075605b3ec44, D),
	(0xeda9b4870bffa826, D), (0xeded7c6cae809f47, D), (0xedee3ed6830aec56, D), (0xedf6f2e374a90532, D),
	(0xee02817c2b296f01, D), (0xee34f4a61c6d45da, D), (0xee7474be16cf27a7, B), (0xee8b747cb7d02105, B),
	(0xee90bca6dcfbd32d, D), (0xee916b3fd8208fe8, B), (0xee9b3849f0fe7014, D), (0xeea1d6843b2feb1e, D),
	(0xeec12fd88ea5cec4, D), (0xeefa931fcee29f45, D), (0xef08ac1862a0995c, D), (0xef7060daa8e273b2, D),
	(0xefc5d1c13654e113, D), (0xefed56178d9cda61, D), (0xf02a259ed4c2612f, D), (0xf07b0c09d3e41b8e, B),
	(0xf0882477fab95ebd, B), (0xf1535dd30dd828f0, D), (0xf187f18f1cd761a5, D), (0xf189cae243fd105a, D),
	(0xf1de157de9974336, D), (0xf1e9dfeb3cfd1012, B), (0xf20bfc418d69a6ef, D), (0xf289e5ba6fee6273, P),
	(0xf29c1395b095b142, D), (0xf2b1315ed5a13808, D), (0xf2bc9626f3569ae1, D), (0xf2c3937143c664f6, D),
	(0xf2e1ca502d16fd15, D), (0xf2f2345409d04e67, B), (0xf30535d0c463d4a3, B), (0xf30eec99e4f9bcb6, D),
	(0xf328425f669a68e6, D), (0xf363aee7e0c3cff1, B), (0xf376685a32a43144, D), (0xf37adb21cab2baae, P),
	(0xf38b165f09961619, B), (0xf3a2591ddc8b4c8b, B), (0xf3f010ae1e6059fb, B), (0xf42a5ef1604c2985, B),
	(0xf4575ac6d5b02600, B), (0xf45b45c29c301cfa, B), (0xf46b9a488544854d, B), (0xf484cda31f64b7de, D),
	(0xf48a56d783786d98, D), (0xf48fe117d128bc9d, D), (0xf4a559c0cace1c92, P), (0xf4c4b9d12390ec2e, D),
	(0xf4d054ce5b78cb7d, B), (0xf504dc615fd9f5a8, D), (0xf534e2fab66fc4f6, D), (0xf541ce3d94d02957, B),
	(0xf54237cb560ccf2f, D), (0xf55178c88be61e28, D), (0xf55e7be906275344, D), (0xf566a2f720679983, D),
	(0xf5788e30421c2fee, D), (0xf5b10db5bf495bb9, P), (0xf5dac932ebf65bc5, B), (0xf60090e00ea67fed, B),
	(0xf60dbde11f249f50, D), (0xf60eef4fab213b30, D), (0xf61570decf2bb108, D), (0xf62e518e38ede309, B),
	(0xf6326be813c2e925, B), (0xf638559cdc2932da, D), (0xf655b0c727dc852f, D), (0xf66f35640d559d32, D),
	(0xf67edd80c4bd3675, D), (0xf6a44cc16b69cd7b, B), (0xf6b2f2483ab7c049, P), (0xf6e4bc9daa3cae27, B),
	(0xf6f04529dafaf023, B), (0xf74a3680b7d633b1, B), (0xf757c53c67da0039, D), (0xf794430cbc6b3701, B),
	(0xf7ad8dd62b183d63, D), (0xf80dcef7d026309f, D), (0xf82af866f92370f0, D), (0xf82f07ea9ce88ac8, D),
	(0xf87981450d2ba1ef, D), (0xf9dfbcbda5ee0c1b, D), (0xf9e4e3811c410387, B), (0xfa328b783408fd85, B),
	(0xfa496863ddec5d3f, B), (0xfa74cdba881da36e, D), (0xfa88c22cbce7b9ca, B), (0xfad3aec216f0847b, D),
	(0xfadcee6edcfbfe37, D), (0xfaedc8c17b9a26e0, D), (0xfaf6f97c147ff3e8, B), (0xfb15f36b2758ef1b, D),
	(0xfb41b31f05dbab26, B), (0xfb47af172b42b1a2, B), (0xfb7f14e640260387, D), (0xfbcf456757d9dd53, B),
	(0xfbdab8ed587115bf, B), (0xfbf3f5040e0ebbdf, B), (0xfc062e3894121e90, D), (0xfc3e5cddf6e62c0b, B),
	(0xfc52a7cfccd25f7f, D), (0xfca3de3af15b8284, D), (0xfd3bf2894e2db871, B), (0xfd7f3c61a26c8c56, B),
	(0xfd9b0fd61ee476e4, D), (0xfdd10668fa186e2a, D), (0xfe35005f322767cc, D), (0xfe3e23d1f71163e3, D),
	(0xfe70603d74886e4f, B), (0xff42f7c0deff494a, B), (0xff4ab5bf37754ced, D), (0xff9f0dad5344e5f4, B),
	(0xffa21adcdff7c59d, D), (0xffaf21680a8c1d45, B), (0xffc141b3345b47fc, D), (0xffcfc1fbf9b96ce4, D),
];

/// PAL q181. Both painted panels on the curved wall use the softer
/// response. The brushed trim remains independent. Sorted for binary search.
pub static SUBDUED: &[u64] = &[0x2e09cefc404e453f, 0x3041ecce6da987bc];

/// R&C1 / R&C2's
/// relative look (the retail colour times the reflection's brightness against the surroundings) shows nothing under R&C3's even skies
/// so R&C3 mixes the reflection itself in:
/// - `metal_env_mix` 0.45: the share of the plain reflection (sky / scene, in the metal's own colour) over the relative look, times
///   metalness (polished 1, brushed 0.9, painted 0.3). Measured on L17: 0.35 -> mean change 5.0 / 7.4 % of the
///   pixels over 16 levels, 0.6 -> 5.6 / 9.4 % with the yellow deck going grey; 0.45 between.
/// - blur: rougher kinds (polished 0.4 -> 0.6, brushed 0.48 -> 0.7, painted 0.45 -> 0.7; above `metal_ssr_rough` 0.5 they also leave
///   the sharp screen walk) and two more sky mips on a reflection (`metal_gloss_sky` 2 -> 3): a soft, glossy reflection, no mirror.
pub static LOOK_KNOBS: &[(&str, f32)] = &[
	("metal_env_mix", 0.22),
	("metal_rough_polished", 0.6),
	("metal_rough_brushed", 0.7),
	("metal_rough_painted", 0.85),
	("metal_gloss_sky", 3.0),
];

/// Hands `LOOK_KNOBS` to the engine (once; veg.rs `plan` calls it at every world load, before the level is drawn).
pub fn install_look() {
	rac_engine::viewer::set_metal_knobs(LOOK_KNOBS);
}

#[cfg(test)]
mod tests {
	use super::*;

	use crate::opt_rows_dead::texture_hash;

	/// The look knobs name real engine knobs once each; the mix is visible but leaves the relative look the larger share.
	#[test]
	fn metal_look_knobs() {
		let mut ids: Vec<&str> = LOOK_KNOBS.iter().map(|k| k.0).collect();
		ids.sort_unstable();
		ids.dedup();
		assert_eq!(ids.len(), LOOK_KNOBS.len());
		assert!(ids.iter().all(|k| k.starts_with("metal_")));
		let mix = LOOK_KNOBS.iter().find(|k| k.0 == "metal_env_mix").unwrap().1;
		assert!(mix > 0.0 && mix < 0.5);
		assert!(LOOK_KNOBS.iter().filter(|k| k.0.starts_with("metal_rough_")).all(|k| k.1 > 0.5), "blurry: every kind above the sharp screen walk");
	}

	#[test]
	fn metal_list_is_sorted_and_unique() {
		assert!(METAL_TEXTURES.windows(2).all(|w| w[0].0 < w[1].0));
		assert!(METAL_TEXTURES.iter().all(|r| r.1 <= 3));
	}

	#[test]
	fn asphalt_and_sidewalk_are_matte() {
		// 13 near the vendor. Road, scuffed and arrow variants, pavement.
		for hash in [
			0xac84efc5becfed99, 0x99c0b4234a5c5672, 0x873c80384de9e7a3,
			0x1c7e502aa3a0eba7, 0xf29ee01e714f9819, 0xa7ced901a11ea9c2,
			0x4da1d8b5e9c376fa, 0xa1f134de40629b81, 0x118e0de7fc591692
		] {
			assert!(METAL_TEXTURES.binary_search_by_key(&hash, |r| r.0).is_err());
		}
		assert!(METAL_TEXTURES.binary_search_by_key(&0x7422a27b6185f2ca, |r| r.0).is_ok(), "stair trim");
	}

	/// Vertical ray grid centred on the level 13 vendor. Includes the asphalt
	/// behind the curb, not just the raised pavement under the paused player.
	#[test]
	#[ignore = "requires PAL disc (RC3_ISO)"]
	fn wall_181() {
		let iso = std::env::var("RC3_ISO").unwrap();
		let (l, _) = rac_formats::rc3::level::load_level_image(&iso, 18).unwrap();
		let w = crate::world::World::from_level(&l, None).unwrap();
		let mut hits = std::collections::BTreeMap::new();
		for mesh in w.terrain.iter().chain(w.ties.iter().map(|t| &t.lods[0])) {
			for &(tex, face) in &mesh.faces {
				let [a,b,c] = face.map(|i| mesh.positions[i as usize]);
				if [a,b,c].iter().all(|p| p[2]<100.) || [a,b,c].iter().all(|p| p[2]>113.) {continue}
				for p in [a,b,c] {
					let dx=p[0]-378.48;
					let dy=p[1]-316.99;
					if dx.hypot(dy)>22. || dx*0.79+dy*0.61>1.0 { continue }
					let k = rac_formats::shrubs::bare_key(tex);
					hits.entry(k).or_insert_with(Vec::new).push(p);
				}
			}
		}
		for (k,v) in hits {
			let Some(t) = w.textures.get(&k) else { continue };
			let h = texture_hash(t);
			let kind = METAL_TEXTURES.iter().find(|r| r.0==h);
			println!("wall {k:x} {h:016x} {:?} {} samples {:.1?}",kind.map(|r|r.1),v.len(),v.iter().step_by(1+v.len()/5).collect::<Vec<_>>());
		}
	}

	#[test]
	#[ignore = "requires PAL disc (RC3_ISO)"]
	fn road_texture() {
		let iso = std::env::var("RC3_ISO").unwrap();
		let (l, _) = rac_formats::rc3::level::load_level_image(&iso, 13).unwrap();
		let w = crate::world::World::from_level(&l, None).unwrap();
		let mut hits = std::collections::BTreeMap::new();
		for mesh in w.terrain.iter().chain(w.ties.iter().map(|t| &t.lods[0])) {
			for &(tex, face) in &mesh.faces {
				let [a, b, c] = face.map(|i| mesh.positions[i as usize]);
				if [a, b, c].iter().all(|p| !(99.0..101.5).contains(&p[2])) { continue; }
				if [a, b, c].iter().all(|p| (p[0] - 280.27).abs() > 25.0 || (p[1] - 366.94).abs() > 25.0) {continue;}
				let (u,v,s,t)=(b[0]-a[0], b[1]-a[1], c[0]-a[0], c[1]-a[1]);
				let d = u*t-v*s;
				if d.abs()<0.0001 {continue;}
				for i in -12..=12 {
					for j in -12..=12 {
						let (x,y) = (280.27 + i as f32 * 0.75 - a[0], 366.94 + j as f32 * 0.75 - a[1]);
						let (p,q)=((x*t-y*s)/d,(u*y-v*x)/d);
						if p<0.0 || q<0.0 || p+q>1.0 {continue;}
						let z=a[2]+(b[2]-a[2])*p+(c[2]-a[2])*q;
						if !(99.0..101.5).contains(&z) {continue;}
						let k = rac_formats::shrubs::bare_key(tex);
						hits.entry(k).or_insert_with(Vec::new).push((i,j,(z*100.0).round() as i32));
					}
				}
			}
		}
		assert!([0x05, 0x0e, 0x10, 0x35].into_iter().all(|k| hits.contains_key(&k)));
		for (k,v) in hits {
			let Some(t) = w.textures.get(&k) else { continue };
			let h = texture_hash(t);
			if matches!(k, 0x05 | 0x0e | 0x10 | 0x35) {
				assert!(!METAL_TEXTURES.iter().any(|r| r.0 == h), "reflective paving at {k:#x}");
			}
			let kind = METAL_TEXTURES.iter().find(|r| r.0==h);
			println!("surface {k:x} {h:016x} {:?} {} samples {:?}",kind.map(|r|r.1),v.len(),v.iter().step_by(1+v.len()/8).collect::<Vec<_>>());
		}
	}

	/// Dev: every level's world textures (terrain, ties, shrubs) as raw RGBA files `L<level>_<key>_<w>x<h>_<hash>.rgba` plus a list
	/// with the faces that use each one, for the contact sheets.
	#[test]
	#[ignore = "reads the R&C3 disc (RC3_ISO); writes RC3_METAL_OUT; RC3_METAL_LEVELS = a comma list (default 0..40)"]
	fn metal_sheet_dump() {
		use std::collections::HashMap;
		use std::fmt::Write;
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		let out = std::env::var("RC3_METAL_OUT").expect("RC3_METAL_OUT");
		let only: Option<Vec<usize>> = std::env::var("RC3_METAL_LEVELS").ok().map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect());
		std::fs::create_dir_all(&out).unwrap();
		let mut list = String::from("level\tkey\tw\th\thash\tterrain\tties\tshrubs\n");
		for level in 0..41usize {
			if only.as_ref().is_some_and(|o| !o.contains(&level)) {
				continue;
			}
			let Ok((l, _raw)) = rac_formats::rc3::level::load_level_image(&iso, level) else { continue };
			let Ok(w) = crate::world::World::from_level(&l, None) else { continue };
			let mut uses: HashMap<u32, [usize; 3]> = HashMap::new();
			let mut count = |m: &rac_formats::mesh::Mesh, k: usize| {
				for f in &m.faces {
					uses.entry(rac_formats::shrubs::bare_key(f.0)).or_default()[k] += 1;
				}
			};
			w.terrain.iter().for_each(|m| count(m, 0));
			w.ties.iter().for_each(|t| count(&t.lods[0], 1));
			w.shrubs.iter().for_each(|s| count(&s.mesh, 2));
			for (key, t) in &w.textures {
				if t.w * t.h != t.rgba.len() {
					continue;
				}
				let h = texture_hash(t);
				let u = uses.get(&(key & rac_formats::mobies::KEY_MASK)).copied().unwrap_or_default();
				if u == [0; 3] {
					continue;
				}
				let raw: Vec<u8> = t.rgba.iter().flatten().copied().collect();
				std::fs::write(format!("{out}/L{level}_{key:x}_{}x{}_{h:016x}.rgba", t.w, t.h), raw).unwrap();
				let _ = writeln!(list, "{level}\t{key:x}\t{}\t{}\t{h:016x}\t{}\t{}\t{}", t.w, t.h, u[0], u[1], u[2]);
			}
			eprintln!("level {level}: {} textures", w.textures.len());
		}
		std::fs::write(format!("{out}/list.tsv"), list).unwrap();
	}
}
