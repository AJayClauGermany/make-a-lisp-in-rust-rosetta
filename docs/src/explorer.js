// The explorer: draws the JSON on explorer.md. No library and no build step;
// `cargo xtask report` writes the data (xtask/src/explorer.rs).
(() => {
  "use strict";
  const root = document.querySelector(".mx");
  const source = document.querySelector(".mx-data");
  if (!root || !source || root.dataset.ready) return;
  root.dataset.ready = "1";
  const DATA = JSON.parse(source.textContent);
  const STD = DATA.baseline;
  const METRICS = new Map(DATA.metrics.map((m) => [m.key, m]));
  const COLOURS = 8; // Hues in explorer.css. Later picks are grey, not a repeat.
  const OVERLAY = 3; // As many shapes as can be told apart on one radar.
  const RANGES = [2, 4, 8, 32, 128];

  // ---- Elements ----------------------------------------------------------
  const add = (node, attributes, children) => {
    for (const [key, value] of Object.entries(attributes || {})) {
      if (value === undefined || value === false || value === null) continue;
      if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
      else if (key === "style") node.style.cssText = value;
      else node.setAttribute(key, value);
    }
    node.append(...[children ?? []].flat(9).filter((c) => c !== null && c !== false));
    return node;
  };
  const h = (tag, attributes, ...children) => add(document.createElement(tag), attributes, children);
  const s = (tag, attributes, ...children) =>
    add(document.createElementNS("http://www.w3.org/2000/svg", tag), attributes, children);
  const at = (value) => value.toFixed(1);

  // ---- Numbers -----------------------------------------------------------
  const significant = (v) => (v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2));
  const seconds = (v) =>
    v === 0 ? "0" : v < 1e-6 ? `${significant(v * 1e9)} ns`
      : v < 1e-3 ? `${significant(v * 1e6)} µs`
        : v < 1 ? `${significant(v * 1e3)} ms` : `${significant(v)} s`;
  const count = (v) =>
    v % 1 && v < 1000 ? significant(v) : Math.round(v).toLocaleString("en-US");
  const format = (metric, v) => {
    switch (metric.unit) {
      case "ns": return seconds(v / 1e9);
      case "ns/elem": return `${seconds(v / 1e9)}/elem`;
      case "ms": return seconds(v / 1e3);
      case "s": return seconds(v);
      case "B": return v >= 1e6 ? `${significant(v / 1e6)} MB` : v >= 1e3 ? `${significant(v / 1e3)} kB` : `${count(v)} B`;
      case "KiB": return v >= 1024 ? `${significant(v / 1024)} MiB` : `${count(v)} KiB`;
      default: return `${count(v)} ${metric.unit}`;
    }
  };
  const times = (r) =>
    `${r >= 9.95 ? r.toFixed(0) : r >= 0.995 ? r.toFixed(1) : r >= 0.0995 ? r.toFixed(2) : r.toFixed(3)}×`;
  const power = (k) => (k < 0 ? `1/${2 ** -k}×` : `${2 ** k}×`);

  // ---- State, kept in the address ----------------------------------------
  const state = {
    slot: DATA.slots[0].slug,
    on: new Map(), // name -> colour slot, or COLOURS when they have run out
    off: new Set(), // metric keys taken off the radar
    range: 8,
    split: false,
    metric: null,
    workload: "",
    values: false,
    scale: "scale.time",
  };
  const slot = () => DATA.slots.find((x) => x.slug === state.slot);

  const pick = (name) => {
    const used = new Set(state.on.values());
    let free = 0;
    while (free < COLOURS && used.has(free)) free += 1;
    state.on.set(name, free);
  };
  // The first few with a time, or failing that with anything.
  const pickDefaults = () => {
    state.on.clear();
    const { names, scores } = slot();
    const measured = scores["time.mean"] || Object.values(scores)[0];
    names
      .filter((name, i) => name !== STD && measured?.values[i])
      .slice(0, OVERLAY)
      .forEach(pick);
  };
  const read = () => {
    const query = new URLSearchParams(location.hash.slice(1));
    const wanted = DATA.slots.find((x) => x.slug === query.get("slot"));
    if (wanted) state.slot = wanted.slug;
    if (query.has("on")) {
      state.on.clear();
      query.get("on").split(",").filter((n) => n !== STD && slot().names.includes(n)).forEach(pick);
    } else pickDefaults();
    state.off = new Set((query.get("off") || "").split(",").filter((k) => METRICS.has(k)));
    if (RANGES.includes(+query.get("range"))) state.range = +query.get("range");
    if (METRICS.has(query.get("metric"))) state.metric = query.get("metric");
  };
  const write = () => {
    const query = [`slot=${state.slot}`, `on=${[...state.on.keys()].join(",")}`];
    if (state.off.size) query.push(`off=${[...state.off].join(",")}`);
    if (state.range !== 8) query.push(`range=${state.range}`);
    if (state.metric) query.push(`metric=${state.metric}`);
    history.replaceState(null, "", `#${query.join("&")}`);
  };

  // ---- Looking things up -------------------------------------------------
  const scoresOf = (key) => slot().scores[key];
  // The value and ratio of implementation `i`, over all workloads or in one.
  const look = (key, i, workload) => {
    const metric = METRICS.get(key);
    const scores = scoresOf(key);
    const values = scores?.values[i];
    const out = { value: null, ratio: null, remark: scores?.remarks?.[i], measured: !!values };
    if (!values) return out;
    const w = workload ? scores.workloads.indexOf(workload) : 0;
    if (workload || scores.workloads.length === 1) out.value = values[w] ?? null;
    if (!workload) out.ratio = scores.ratios[i];
    else {
      const std = (scores.std?.[i] || scores.values[slot().names.indexOf(STD)])?.[w];
      const [a, b] = [out.value + metric.smooth, std + metric.smooth];
      if (out.value !== null && std !== undefined && std !== null && a > 0 && b > 0) out.ratio = a / b;
    }
    return out;
  };
  const cost = (metric, ratio) => (metric.better === "higher" ? 1 / ratio : ratio);
  const colour = (name) => {
    const n = state.on.get(name);
    return n === undefined ? "" : n < COLOURS ? `--c:var(--s${n + 1})` : "--c:var(--quiet)";
  };
  const describe = (key, name, looked) => {
    const metric = METRICS.get(key);
    const lines = [h("b", {}, `${name} · ${metric.title}`)];
    if (!looked.measured) lines.push(looked.remark ? `not measured: ${looked.remark}` : "not measured");
    else {
      if (looked.value !== null) lines.push(format(metric, looked.value));
      if (looked.ratio !== null && name !== STD) {
        const c = cost(metric, looked.ratio);
        const verdict = c === 1 ? "the same" : c < 1 ? "better" : "worse";
        lines.push(h("div", {}, `${times(looked.ratio)} ${STD} (${verdict})`));
      }
      if (looked.remark) lines.push(h("div", {}, looked.remark));
    }
    return lines;
  };

  // Points lie on top of each other, so a tooltip is about all of them.
  const describeAll = (metric, names) => [h("b", {}, metric.title), names.map((name) => {
    const looked = look(metric.key, slot().names.indexOf(name));
    const parts = [
      looked.value === null ? null : format(metric, looked.value),
      looked.ratio === null ? null : `${times(looked.ratio)} ${STD}`,
      looked.measured && looked.ratio !== null ? looked.remark : null,
    ].filter(Boolean);
    return h("div", {}, `${name}: ${parts.join(", ") || looked.remark || "not measured"}`);
  })];

  // ---- Tooltip -----------------------------------------------------------
  const tip = h("div", { class: "mx-tip", hidden: "" });
  const place = (x, y) => {
    const box = tip.getBoundingClientRect();
    tip.style.left = `${Math.max(4, Math.min(x + 14, innerWidth - box.width - 8))}px`;
    tip.style.top = `${y + 16 + box.height > innerHeight ? Math.max(4, y - box.height - 12) : y + 16}px`;
  };
  const tipped = (content) => {
    const show = (x, y) => {
      tip.replaceChildren(...[content()].flat(9));
      tip.hidden = false;
      place(x, y);
    };
    return {
      onpointermove: (e) => show(e.clientX, e.clientY),
      onpointerleave: () => { tip.hidden = true; },
      onfocus: (e) => {
        const box = e.target.getBoundingClientRect();
        show(box.left + box.width / 2, box.top + box.height / 2);
      },
      onblur: () => { tip.hidden = true; },
    };
  };

  // ---- Marks: a shape per colour, so hue is never the only difference ------
  const mark = (name, x, y, r, extra = "") => {
    const n = (state.on.get(name) ?? 0) % 4;
    const cls = `mark ${extra}`;
    if (n === 0) return s("circle", { class: cls, cx: at(x), cy: at(y), r });
    const points = {
      1: [[-r, -r], [r, -r], [r, r], [-r, r]],
      2: [[0, -r * 1.25], [r * 1.2, r], [-r * 1.2, r]],
      3: [[0, -r * 1.35], [r * 1.35, 0], [0, r * 1.35], [-r * 1.35, 0]],
    }[n];
    return s("polygon", { class: cls, points: points.map(([a, b]) => `${at(x + a)},${at(y + b)}`).join(" ") });
  };
  const focusOn = (name) => {
    for (const plot of root.querySelectorAll(".mx-plot")) {
      plot.classList.toggle("focus", !!name && state.on.has(name));
      for (const series of plot.querySelectorAll(".series")) series.classList.toggle("on", series.dataset.name === name);
    }
  };

  // ---- Radar -------------------------------------------------------------
  const axes = () => DATA.metrics.filter((m) => m.axis && scoresOf(m.key)?.ratios.some((r) => r !== null));
  const radar = (names, { width, height, radius, font }) => {
    const shown = axes().filter((m) => !state.off.has(m.key));
    if (shown.length < 3) return h("p", {}, "Switch on at least three axes.");
    const [cx, cy, inner] = [width / 2, height / 2, radius * 0.12];
    const limit = Math.log2(state.range);
    const angle = (i) => (i / shown.length) * 2 * Math.PI - Math.PI / 2;
    const reach = (gain) => inner + ((gain + limit) / (2 * limit)) * (radius - inner);
    const point = (i, r) => [cx + r * Math.cos(angle(i)), cy + r * Math.sin(angle(i))];
    const svg = s("svg", {
      viewBox: `0 0 ${width} ${height}`, role: "img", style: `max-width:${width}px;font-size:${font}px`,
      "aria-label": `Radar of ${names.join(", ")} against ${STD} on ${shown.length} axes; the table below has the numbers`,
    });
    const ring = (gain, cls) => s("polygon", {
      class: cls, points: shown.map((_, i) => point(i, reach(gain)).map(at).join(",")).join(" "),
    });
    const step = limit > 3 ? limit : 1;
    for (let gain = -limit; gain <= limit; gain += step) if (gain) svg.append(ring(gain, "grid"));
    shown.forEach((metric, i) => {
      const [x1, y1] = point(i, inner);
      const [x2, y2] = point(i, radius);
      const [lx, ly] = point(i, radius + 12);
      const cos = Math.cos(angle(i));
      svg.append(
        s("line", { class: "grid", x1: at(x1), y1: at(y1), x2: at(x2), y2: at(y2) }),
        s("text", {
          class: "t", x: at(lx), y: at(ly + 4 + 5 * Math.sin(angle(i))),
          "text-anchor": Math.abs(cos) < 0.1 ? "middle" : cos > 0 ? "start" : "end",
          ...tipped(() => [...describeAll(metric, names), h("small", {}, metric.what)]),
        }, metric.axis),
      );
    });
    svg.append(ring(0, "std"));
    for (const name of names) {
      const index = slot().names.indexOf(name);
      const spots = shown.map((metric, i) => {
        const looked = look(metric.key, index);
        if (looked.ratio === null) return null;
        const gain = -Math.log2(cost(metric, looked.ratio));
        const clamped = Math.max(-limit, Math.min(limit, gain));
        return { xy: point(i, reach(clamped)), edge: Math.abs(gain) > limit + 1e-9, metric, looked };
      });
      const group = s("g", { class: "series", "data-name": name, style: colour(name) });
      const whole = spots.every(Boolean);
      const all = spots.filter(Boolean).map((p) => p.xy.map(at).join(",")).join(" ");
      if (whole) group.append(s("polygon", { class: "area", points: all }));
      // A line only between neighbours that were both measured.
      const path = spots.map((p, i) => {
        const next = spots[(i + 1) % spots.length];
        return p && next ? `M${p.xy.map(at).join(",")}L${next.xy.map(at).join(",")}` : "";
      }).join("");
      group.append(s("path", { class: "line", d: path }));
      for (const p of spots.filter(Boolean)) {
        group.append(s("g", {
          tabindex: 0, role: "img", "aria-label": `${name}, ${p.metric.title}: ${times(p.looked.ratio)} ${STD}`,
          ...tipped(() => describeAll(p.metric, names)),
        }, mark(name, ...p.xy, font > 11 ? 4.5 : 3.5, p.edge ? "edge" : ""), s("circle", { class: "hit", cx: at(p.xy[0]), cy: at(p.xy[1]), r: 11 })));
      }
      svg.append(group);
    }
    // The scale, along the first axis and on top of the shapes.
    const scale = [[limit, `${state.range}× better`], [0, STD], [-limit, `${state.range}× worse`]];
    for (const [gain, label] of scale) {
      svg.append(s("text", { class: "m", x: at(cx + 5), y: at(cy - reach(gain) + (gain > 0 ? 13 : gain ? 12 : -4)), "font-size": font - 1 }, label));
    }
    return svg;
  };
  const radars = () => {
    const names = [...state.on.keys()];
    if (!names.length) return h("p", {}, "Switch on an implementation above.");
    const small = { width: 360, height: 270, radius: 95, font: 11 };
    const large = { width: 660, height: 480, radius: 185, font: 12.5 };
    if (names.length <= OVERLAY && !state.split) return radar(names, root.clientWidth < 520 ? small : large);
    return h("div", { class: "mx-facets" }, names.map((name) =>
      h("figure", {}, h("figcaption", {}, name), radar([name], small))));
  };

  // ---- Bars --------------------------------------------------------------
  const barPath = (from, to, top, bottom) => {
    const r = Math.min(4, Math.abs(to - from));
    const turn = to >= from ? to - r : to + r;
    return `M${at(from)},${at(top)}H${at(turn)}Q${at(to)},${at(top)} ${at(to)},${at(top + r)}V${at(bottom - r)}Q${at(to)},${at(bottom)} ${at(turn)},${at(bottom)}H${at(from)}Z`;
  };
  // Whether anything but std itself has a ratio in the chosen metric.
  const relative = () => scoresOf(state.metric).ratios.some((r, i) => r !== null && slot().names[i] !== STD);
  const bars = () => {
    const metric = METRICS.get(state.metric);
    const scores = scoresOf(state.metric);
    const one = scores.workloads.length === 1 || state.workload;
    const values = one && (state.values || !relative());
    const rows = slot().names.map((name, i) => {
      const looked = look(state.metric, i, state.workload);
      return { name, looked, shown: values ? looked.value : looked.ratio };
    });
    const known = rows.filter((r) => r.shown !== null);
    if (!known.length) return h("p", {}, `${STD} has nothing comparable here; switch to values.`);
    const sign = metric.better === "higher" ? -1 : 1;
    known.sort((a, b) => sign * (a.shown - b.shown) || a.name.localeCompare(b.name));
    const missing = rows.filter((r) => r.shown === null);

    const [width, rowHeight, top] = [680, 26, 6];
    const label = Math.max(...rows.map((r) => r.name.length)) * 7.2 + 20;
    const room = values ? 96 : 52;
    const left = values ? label : label + room;
    const plot = width - left - room;
    const bottom = top + rowHeight * known.length + 4;
    const svg = s("svg", {
      viewBox: `0 0 ${width} ${bottom + 24}`, role: "img", style: `max-width:${width}px;min-width:480px`,
      "aria-label": `${metric.title} of every ${slot().title} implementation, best first`,
    });
    let x;
    let zero;
    if (values) {
      const most = Math.max(...known.map((r) => r.shown)) || 1;
      x = (v) => left + (v / most) * plot;
      zero = left;
      svg.append(s("line", { class: "axis", x1: left, x2: left, y1: top, y2: bottom }));
    } else {
      const logs = known.map((r) => Math.log2(r.shown));
      const lo = Math.min(-1, Math.floor(Math.min(...logs)));
      const hi = Math.max(1, Math.ceil(Math.max(...logs)));
      x = (v) => left + ((Math.log2(v) - lo) / (hi - lo)) * plot;
      zero = x(1);
      const step = Math.ceil((hi - lo) / 8);
      for (let k = lo; k <= hi; k += 1) {
        if (k % step) continue;
        svg.append(
          s("line", { class: k ? "grid" : "axis", x1: at(x(2 ** k)), x2: at(x(2 ** k)), y1: top, y2: bottom }),
          s("text", { class: "m", x: at(x(2 ** k)), y: bottom + 16, "text-anchor": "middle" }, power(k)),
        );
      }
    }
    known.forEach((row, i) => {
      const middle = top + rowHeight * (i + 0.5);
      const end = x(row.shown);
      const before = end < zero;
      const isStd = row.name === STD;
      const toggle = () => { if (!isStd) flip(row.name); };
      svg.append(s("g", {
        class: "row", style: colour(row.name), tabindex: 0, role: "button",
        "aria-pressed": isStd ? undefined : String(state.on.has(row.name)),
        "aria-label": `${row.name}: ${values ? format(metric, row.shown) : times(row.shown)}`,
        onclick: toggle,
        onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } },
        ...tipped(() => describe(state.metric, row.name, row.looked)),
      },
      s("rect", { class: "hit", x: 0, y: at(middle - rowHeight / 2), width, height: rowHeight }),
      s("text", { class: "t", x: at(label - 10), y: at(middle + 4), "text-anchor": "end", "font-weight": state.on.has(row.name) ? 700 : 400 }, row.name),
      isStd && !values
        ? s("circle", { class: "t", cx: at(zero), cy: at(middle), r: 5 })
        : s("path", { class: "bar", d: barPath(zero, end, middle - 8, middle + 8), "fill-opacity": state.on.has(row.name) ? 1 : 0.5 }),
      s("text", { class: "t", x: at(before ? end - 6 : end + (isStd && !values ? 10 : 6)), y: at(middle + 4), "text-anchor": before ? "end" : "start" },
        values ? format(metric, row.shown) : times(row.shown))));
    });
    const better = metric.better === "higher" ? "longer" : "shorter";
    const reasons = new Map();
    for (const { name, looked } of missing) {
      const why = looked.remark && !looked.measured ? looked.remark : looked.measured ? `nothing comparable in ${STD}` : "not measured";
      reasons.set(why, [...(reasons.get(why) || []), name]);
    }
    return [svg, h("p", {},
      `${metric.what[0].toUpperCase()}${metric.what.slice(1)}. `,
      values ? `${better[0].toUpperCase()}${better.slice(1)} is better. ` : metric.better === "higher" ? "Right of 1× is better. " : "Left of 1× is better. ",
      metric.smooth && !values ? `${metric.smooth} is added to both sides before dividing, because a count can be zero. ` : "",
      "Click a bar to switch it on or off above.",
      [...reasons].map(([why, names]) => ` Missing: ${names.join(", ")} (${why}).`))];
  };

  // ---- Lines over input size ---------------------------------------------
  const sizes = () => ["scale.time", "scale.bytes"].filter(scoresOf);
  const scaling = () => {
    const metric = METRICS.get(state.scale);
    const { workloads, values } = scoresOf(state.scale);
    const groups = new Map();
    workloads.forEach((w, i) => {
      const cut = w.lastIndexOf("/");
      const group = w.slice(0, cut);
      groups.set(group, [...(groups.get(group) || []), { size: +w.slice(cut + 1), i }]);
    });
    const names = [STD, ...state.on.keys()];
    return h("div", { class: "mx-facets" }, [...groups].map(([group, points]) => {
      const series = names.map((name) => {
        const own = values[slot().names.indexOf(name)];
        return { name, points: points.map((p) => ({ size: p.size, value: own?.[p.i] ?? null })).filter((p) => p.value > 0) };
      }).filter((line) => line.points.length);
      const all = series.flatMap((line) => line.points.map((p) => p.value));
      if (!all.length) return null;
      const [width, height, left, right, top, bottom] = [350, 230, 62, 24, 10, 198];
      const [lo, hi] = [Math.log10(Math.min(...all)) - 0.08, Math.log10(Math.max(...all)) + 0.08];
      const span = Math.max(hi - lo, 0.5);
      const middle = (lo + hi) / 2;
      const y = (v) => bottom - ((Math.log10(v) - (middle - span / 2)) / span) * (bottom - top);
      const [first, last] = [Math.log(points[0].size), Math.log(points[points.length - 1].size)];
      const x = (size) => left + ((Math.log(size) - first) / (last - first)) * (width - left - right);
      const svg = s("svg", {
        viewBox: `0 0 ${width} ${height}`, role: "img",
        "aria-label": `${metric.title}: ${group} at growing sizes for ${series.map((l) => l.name).join(", ")}`,
      });
      const steps = span > 1.6 ? [1] : span > 0.8 ? [1, 3] : [1, 1.5, 2, 3, 5, 7];
      for (let e = Math.floor(lo) - 1; e <= hi + 1; e += 1) {
        for (const m of steps) {
          const v = m * 10 ** e;
          if (y(v) < top || y(v) > bottom) continue;
          svg.append(
            s("line", { class: "grid", x1: left, x2: width - right, y1: at(y(v)), y2: at(y(v)) }),
            s("text", { class: "m", x: left - 6, y: at(y(v) + 4), "text-anchor": "end", "font-size": 11 }, format(metric, v).replace(/\/?.?elem$/, "").replace(" B", " B")),
          );
        }
      }
      for (const p of points) {
        svg.append(s("text", { class: "m", x: at(x(p.size)), y: bottom + 18, "text-anchor": "middle", "font-size": 11 }, p.size.toLocaleString("en-US")));
      }
      // std last, or it would hide under a line that equals it.
      for (const line of [...series.slice(1), series[0]]) {
        const isStd = line.name === STD;
        const d = line.points.map((p, i) => `${i ? "L" : "M"}${at(x(p.size))},${at(y(p.value))}`).join("");
        svg.append(s("g", { class: "series", "data-name": line.name, style: colour(line.name) },
          s("path", { class: isStd ? "std" : "line", d }),
          line.points.map((p) => s("g", {
            tabindex: 0, role: "img", "aria-label": `${line.name} at ${p.size}: ${format(metric, p.value)}`,
            ...tipped(() => [
              h("b", {}, `${group.replace("scale/", "")}, size ${p.size.toLocaleString("en-US")}`),
              series.map((l) => {
                const there = l.points.find((q) => q.size === p.size);
                return there && h("div", {}, `${l.name}: ${format(metric, there.value)}`);
              }).filter(Boolean),
            ]),
          }, isStd ? s("circle", { class: "t", cx: at(x(p.size)), cy: at(y(p.value)), r: 2.5 }) : mark(line.name, x(p.size), y(p.value), 4),
          s("circle", { class: "hit", cx: at(x(p.size)), cy: at(y(p.value)), r: 11 })))));
      }
      return h("figure", {}, h("figcaption", {}, group.replace("scale/", "")), svg);
    }));
  };

  // ---- Table -------------------------------------------------------------
  const table = () => {
    const names = [STD, ...state.on.keys()];
    return h("table", {},
      h("thead", {}, h("tr", {}, h("th", {}, "metric"), names.map((n) => h("th", {}, n)))),
      h("tbody", {}, DATA.metrics.filter((m) => scoresOf(m.key)).map((metric) =>
        h("tr", {}, h("td", { title: metric.what }, metric.title), names.map((name) => {
          const looked = look(metric.key, slot().names.indexOf(name));
          const value = looked.value === null ? null : format(metric, looked.value);
          const ratio = looked.ratio === null || name === STD ? null : times(looked.ratio);
          const text = value && ratio ? [value, " ", h("small", {}, ratio)] : value || ratio || (looked.measured ? "1×" : "–");
          return h("td", { title: looked.remark }, text);
        })))));
  };

  // ---- Controls ----------------------------------------------------------
  const select = (label, options, value, change) => h("label", {}, label,
    h("select", { onchange: (e) => change(e.target.value) }, options.map((o) =>
      o.group
        ? h("optgroup", { label: o.group }, o.options.map((p) => h("option", { value: p.value, selected: p.value === value ? "" : undefined }, p.text)))
        : h("option", { value: o.value, selected: o.value === value ? "" : undefined }, o.text))));
  const flip = (name) => {
    if (!state.on.delete(name)) pick(name);
    draw();
  };
  const button = (text, click) => h("button", { type: "button", onclick: click }, text);

  const views = {};
  for (const name of ["pick", "radar", "bars", "scale", "table"]) views[name] = h("section", {});

  const drawPick = () => {
    const { names, notes, scores } = slot();
    const option = (x) => ({ value: x.slug, text: x.title });
    views.pick.replaceChildren(
      h("div", { class: "mx-bar" },
        select("Compare", [
          { group: "Components", options: DATA.slots.filter((x) => !x.part).map(option) },
          { group: "Parts", options: DATA.slots.filter((x) => x.part).map(option) },
        ], state.slot, (value) => { state.slot = value; state.workload = ""; pickDefaults(); draw(); }),
        button("All", () => { names.filter((n) => n !== STD && !state.on.has(n)).forEach(pick); draw(); }),
        button("None", () => { state.on.clear(); draw(); })),
      h("div", { class: "mx-chips", role: "group", "aria-label": "Implementations" }, names.map((name, i) => {
        if (name === STD) return null;
        const on = state.on.has(name);
        const measured = Object.values(scores).some((x) => x.values[i]);
        return h("button", {
          type: "button", "aria-pressed": String(on), style: colour(name), title: notes[i],
          onclick: () => flip(name), onpointerenter: () => focusOn(name), onpointerleave: () => focusOn(null),
        }, on ? s("svg", { viewBox: "0 0 12 12", "aria-hidden": "true" }, mark(name, 6, 6, 4)) : null, measured ? name : `${name} (no data)`);
      })));
  };
  const drawRadar = () => {
    const many = state.on.size > OVERLAY;
    views.radar.replaceChildren(
      h("h3", {}, "All axes at once"),
      h("p", {}, `Further out is better; the dashed ring is ${STD}. Hover a name above to pick it out.`
        + (many ? ` More than ${OVERLAY} shapes on one radar cannot be told apart, so each has its own.` : "")),
      h("div", { class: "mx-bar" },
        select("Edge of the chart", RANGES.map((r) => ({ value: String(r), text: `${r}× better or worse` })), String(state.range),
          (value) => { state.range = +value; draw(); }),
        many ? null : button(state.split ? "Overlay" : "Side by side", () => { state.split = !state.split; draw(); })),
      h("div", { class: "mx-plot" }, radars()),
      h("details", { open: state.axesOpen ? "" : undefined, ontoggle: (e) => { state.axesOpen = e.target.open; } },
        h("summary", {}, `Axes (${axes().filter((m) => !state.off.has(m.key)).length} of ${axes().length})`),
        h("div", { class: "mx-chips", role: "group", "aria-label": "Axes" }, axes().map((m) =>
          h("button", {
            type: "button", "aria-pressed": String(!state.off.has(m.key)), title: m.what,
            onclick: () => { if (!state.off.delete(m.key)) state.off.add(m.key); draw(); },
          }, m.axis)))));
  };
  const drawBars = () => {
    const usable = DATA.metrics.filter((m) => scoresOf(m.key));
    if (!usable.length) { views.bars.replaceChildren(); return; }
    if (!scoresOf(state.metric)) { state.metric = usable[0].key; state.workload = ""; }
    const { workloads } = scoresOf(state.metric);
    if (!workloads.includes(state.workload)) state.workload = "";
    const one = workloads.length === 1 || state.workload;
    views.bars.replaceChildren(
      h("h3", {}, "One metric"),
      h("div", { class: "mx-bar" },
        select("Metric", usable.map((m) => ({ value: m.key, text: m.title })), state.metric,
          (value) => { state.metric = value; state.workload = ""; draw(); }),
        workloads.length > 1
          ? select("Workload", [
            { value: "", text: METRICS.get(state.metric).largest ? "largest sizes, mean" : `all ${workloads.length}, geometric mean` },
            ...workloads.map((w) => ({ value: w, text: w })),
          ], state.workload, (value) => { state.workload = value; draw(); })
          : null,
        one && relative() ? button(state.values ? `Relative to ${STD}` : "Show values", () => { state.values = !state.values; draw(); }) : null),
      h("div", { class: "mx-plot" }, bars()));
  };
  const drawScale = () => {
    const usable = sizes();
    if (!usable.length) { views.scale.replaceChildren(); return; }
    if (!usable.includes(state.scale)) state.scale = usable[0];
    const labels = { "scale.time": "Time per element", "scale.bytes": "Bytes allocated per element" };
    views.scale.replaceChildren(
      h("h3", {}, "Growing inputs"),
      h("p", {}, "Cost per element at each input size, both axes logarithmic. A flat line scales linearly; where lines cross, the choice depends on the size."),
      h("div", { class: "mx-bar" }, select("Show", usable.map((key) => ({ value: key, text: labels[key] })), state.scale, (value) => { state.scale = value; draw(); })),
      h("div", { class: "mx-plot" }, scaling()));
  };
  const drawTable = () => views.table.replaceChildren(
    h("h3", {}, "The numbers"),
    h("p", {}, `The value where a metric has only one, and the ratio to ${STD}.`),
    h("div", { class: "mx-table" }, table()));

  // Redrawing replaces the control that was used; give it the focus back.
  const draw = () => {
    const controls = () => [...root.querySelectorAll("select, button, [tabindex]")];
    const active = document.activeElement;
    const label = active && root.contains(active) ? [active.tagName, active.getAttribute("aria-label"), active.closest("label, button")?.firstChild?.textContent ?? active.textContent] : null;
    const id = (e) => [e.tagName, e.getAttribute("aria-label"), e.closest("label, button")?.firstChild?.textContent ?? e.textContent].join();
    tip.hidden = true;
    drawPick();
    drawRadar();
    drawBars();
    drawScale();
    drawTable();
    if (label) controls().find((e) => id(e) === label.join())?.focus({ preventScroll: true });
    write();
  };

  // ---- Theme: the page's own text colour says whether it is dark ----------
  const theme = () => {
    const [r, g, b] = getComputedStyle(root).color.match(/[\d.]+/g).map(Number);
    root.toggleAttribute("data-dark", r * 0.3 + g * 0.6 + b * 0.1 > 128);
    let node = root;
    while (node) {
      const background = getComputedStyle(node).backgroundColor;
      if (!/^(transparent|rgba\(.*, 0\))$/.test(background)) {
        root.style.setProperty("--surface", background);
        break;
      }
      node = node.parentElement;
    }
  };
  new MutationObserver(theme).observe(document.documentElement, { attributes: true, attributeFilter: ["class", "data-theme"] });

  root.replaceChildren(...Object.values(views), tip);
  theme();
  read();
  draw();
  addEventListener("hashchange", () => { read(); draw(); });
})();
