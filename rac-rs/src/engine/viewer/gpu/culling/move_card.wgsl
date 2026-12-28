	// Placement has no colour job. UVs, lights and ice stay in the buffer.
	if (flags == 4u) {
		let delta = vec3<u32>(tasks[o + 2u], tasks[o + 4u], tasks[o + 5u]);
		for (var axis = 0u; axis < 3u; axis++) {
			let base = ieee_add(stat[v * 8u + axis], delta[axis]);
			let morph = ieee_mul(q, stat[v * 8u + 3u + axis]);
			vbuf[v * 16u + axis] = ieee_add(base, morph);
		}
		return;
	}
	if (flags == 8u || flags == 16u) {
		let src = tasks[o + 7u] + li * select(3u, 6u, flags == 16u);
		for (var axis = 0u; axis < 3u; axis++) {
			vbuf[v * 16u + axis] = tasks[src + axis];
			if (flags == 16u) {
				vbuf[v * 16u + 5u + axis] = tasks[src + 3u + axis];
			}
		}
		return;
	}
