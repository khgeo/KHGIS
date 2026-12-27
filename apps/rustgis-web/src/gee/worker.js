// Earth Engine Code's runner: a Web Worker that runs a script written for Google Earth Engine's
// Code Editor, with Google's own Earth Engine JavaScript client. What the Code Editor adds to the
// client (Map, print, ui, Chart, Export) is here, and says what it does to the page in messages:
// KHGIS draws the layers, the Console, the charts and the widgets.
//
// A script may only reach Earth Engine: every request goes through the XMLHttpRequest below, which
// refuses other addresses, and what else a worker could reach (the page's storage, other
// workers) is taken away before the script runs.
"use strict";
(() => {
  const post = self.postMessage.bind(self);
  const RealXhr = self.XMLHttpRequest;
  const later = self.setTimeout.bind(self);
  const HOSTS = ["earthengine.googleapis.com", "content-earthengine.googleapis.com", "earthengine-highvolume.googleapis.com"];
  // Map tiles and pictures come from Earth Engine itself: their addresses need no sign-in.
  const TILES = "https://earthengine.googleapis.com";
  const PRINT_LIMIT = 5000;
  let ee = null;
  let bridge = null;
  let view = { center: [105, 12.5], zoom: 7, bounds: [102, 10, 108, 15], scale: 1000 };
  let ids = 0;
  // Work not answered yet; the script is done when there is none.
  let open = 0;
  let ran = false;

  const begin = () => { open += 1; };
  const end = () => { open -= 1; settle(); };
  const settle = () => { if (ran && open === 0) post({ t: "idle" }); };

  // ------------------------------------------------------------------ requests
  function allowed(url) {
    const u = new URL(url);
    if (bridge && url.startsWith(bridge + "/")) return u;
    if (u.protocol === "https:" && HOSTS.includes(u.hostname)) return u;
    throw new Error("a script may only reach Earth Engine, not " + u.hostname);
  }
  class Xhr extends RealXhr {
    open(method, url, ...rest) {
      const u = allowed(String(url));
      this.viaBridge = !!bridge && u.href.startsWith(bridge + "/");
      return super.open(method, u.href, ...rest);
    }
    setRequestHeader(name, value) {
      // The bridge signs in by itself; a browser refuses to send it headers it doesn't list.
      if (this.viaBridge && !/^(content-type|authorization)$/i.test(name)) return;
      if (/^user-agent$/i.test(name)) return;
      super.setRequestHeader(name, value);
    }
  }

  // ------------------------------------------------------------------ values
  const isEe = (v) => v instanceof ee.ComputedObject;
  const kind = (v) => (v && typeof v.name === "function" ? String(v.name()) : "");
  function plain(v, depth = 0) {
    if (v === undefined) return { text: "undefined" };
    if (v === null || typeof v === "number" || typeof v === "string" || typeof v === "boolean") {
      return typeof v === "number" && !Number.isFinite(v) ? String(v) : v;
    }
    if (typeof v === "function") return "function " + (v.name || "");
    if (v instanceof Date) return v.toISOString();
    if (isEe(v)) return "ee." + kind(v);
    if (depth > 6) return "…";
    if (Array.isArray(v)) return v.slice(0, PRINT_LIMIT).map((x) => plain(x, depth + 1));
    const out = {};
    for (const k of Object.keys(v).slice(0, PRINT_LIMIT)) out[k] = plain(v[k], depth + 1);
    return out;
  }
  const said = (e) => {
    const m = e && e.message ? e.message : String(e);
    return m.replace(/^Error: /, "");
  };
  function valueOf(obj) {
    return new Promise((ok, no) => {
      begin();
      try {
        obj.evaluate((v, err) => {
          if (err) no(new Error(err)); else ok(v);
          end();
        });
      } catch (e) {
        no(e);
        end();
      }
    });
  }
  // A collection is printed as far as the Code Editor prints one.
  function printable(v) {
    if (v instanceof ee.FeatureCollection || v instanceof ee.ImageCollection) return v.limit(PRINT_LIMIT);
    return v;
  }

  function print(...args) {
    for (const a of args) {
      const id = ++ids;
      if (a instanceof Widget) {
        post({ t: "print", id, widget: a.tree() });
        a.root = { place: "console", id };
        continue;
      }
      if (a === undefined || a === null || !isEe(a)) {
        post({ t: "print", id, value: plain(a) });
        continue;
      }
      post({ t: "print", id, wait: kind(a) });
      valueOf(printable(a)).then(
        (v) => post({ t: "printed", id, type: kind(a), value: plain(v) }),
        (e) => post({ t: "printed", id, error: said(e) }),
      );
    }
  }

  // ------------------------------------------------------------------ a list the Code Editor's
  // Map.layers() and ui.Panel.widgets() are
  class ActiveList {
    constructor(items, changed) { this.items = items || []; this.changed = changed || (() => {}); }
    length() { return this.items.length; }
    get(i) { return this.items[i]; }
    set(i, v) { this.items[i] = v; this.changed(); return v; }
    add(v) { this.items.push(v); this.changed(); return v; }
    insert(i, v) { this.items.splice(i, 0, v); this.changed(); return v; }
    remove(v) { const i = this.items.indexOf(v); if (i >= 0) { this.items.splice(i, 1); this.changed(); } return v; }
    reset(list) { const was = this.items; this.items = [...(list || [])]; this.changed(); return was; }
    forEach(f) { this.items.forEach(f); }
    map(f) { return this.items.map(f); }
    getJsArray() { return [...this.items]; }
    indexOf(v) { return this.items.indexOf(v); }
  }

  // ------------------------------------------------------------------ the map
  // Layers are told in the order they were asked for, whichever Earth Engine answers first, so
  // they stack as the script has them.
  const asked = [];
  function tellLayer(slot, m) {
    slot.m = m;
    while (asked.length && asked[0].m) post(asked.shift().m);
  }
  // Nothing is drawn until the script has run through: only then is it known which maps it shows,
  // and in what.
  let ready = false;
  let shownMaps = [];
  class Layer {
    constructor(object, vis, name, shown = true, opacity = 1) {
      if (object && typeof object === "object" && !isEe(object) && "eeObject" in object) {
        ({ eeObject: object, visParams: vis, name, shown = true, opacity = 1 } = object);
      }
      this.id = ++ids;
      this.map = null;
      this.sent = false;
      this.object = object;
      this.vis = vis || {};
      this.title = name;
      this.on = shown !== false;
      this.clear = Number.isFinite(opacity) ? opacity : 1;
    }
    getEeObject() { return this.object; }
    getName() { return this.title; }
    getShown() { return this.on; }
    getOpacity() { return this.clear; }
    getVisParams() { return this.vis; }
    setEeObject(o) { this.object = o; this.send(); return this; }
    setVisParams(v) { this.vis = v || {}; this.send(); return this; }
    setName(n) { this.title = n; this.look(); return this; }
    setShown(v) { this.on = !!v; this.look(); return this; }
    setOpacity(v) { this.clear = v; this.look(); return this; }
    look() { if (this.sent) post({ t: "layerLook", id: this.id, name: this.title, shown: this.on, opacity: this.clear }); }
    send() {
      if (!this.sent) return;
      const all = this.map.all.items;
      const at = all.indexOf(this);
      const name = this.title || "Layer " + (at < 0 ? all.length : at + 1);
      this.title = name;
      const head = { id: this.id, map: this.map.id, name, shown: this.on, opacity: this.clear, vis: plain(this.vis) };
      begin();
      const slot = {};
      asked.push(slot);
      const failed = (e) => { tellLayer(slot, { t: "layer", ...head, error: said(e) }); end(); };
      try {
        const image = drawable(this.object, this.vis);
        image.getMapId(image === this.object || this.object instanceof ee.ImageCollection ? this.vis : {}, (m, err) => {
          if (err || !m) return failed(err || "no map");
          tellLayer(slot, { t: "layer", ...head, url: m.urlFormat });
          return end();
        });
      } catch (e) {
        failed(e);
      }
    }
  }
  // What is drawn for an object: an image itself, a collection's mosaic, shapes in a colour.
  function drawable(o, vis) {
    if (o instanceof ee.Image) return o;
    if (o instanceof ee.ImageCollection) return o.mosaic();
    if (o instanceof ee.Geometry) o = ee.FeatureCollection([ee.Feature(o)]);
    else if (o instanceof ee.Feature) o = ee.FeatureCollection([o]);
    if (o instanceof ee.FeatureCollection) {
      const c = String((vis && vis.color) || "000000").replace(/^#/, "");
      const solid = /^[0-9a-f]{6}([0-9a-f]{2})?$/i.test(c);
      return o.style({ color: solid ? c.slice(0, 6) : c, fillColor: solid ? c.slice(0, 6) + "50" : "00000050", width: 2, pointSize: 4 });
    }
    if (isEe(o)) return ee.Image(o);
    throw new Error("Map.addLayer takes an Image, a collection, a Feature or a Geometry");
  }
  const once = {};
  const note = (key, text) => { if (!once[key]) { once[key] = true; post({ t: "note", text }); } };

  // ------------------------------------------------------------------ widgets
  class Style {
    constructor(changed, first) { this.all = { ...(first || {}) }; this.changed = changed; }
    set(k, v) { if (typeof k === "object") Object.assign(this.all, k); else this.all[k] = v; this.changed(); return this; }
    get(k) { return this.all[k]; }
    getInfo() { return { ...this.all }; }
  }
  const widgets = new self.Map();
  class Widget {
    constructor(type, props, style) {
      this.id = ++ids;
      this.type = type;
      this.props = props || {};
      this.parent = null;
      this.root = null;
      this.look = new Style(() => this.changed(), style);
      this.handlers = [];
      widgets.set(this.id, this);
    }
    style() { return this.look; }
    changed() {
      let w = this;
      for (let i = 0; w && !w.root && i < 50; i += 1) w = w.parent;
      if (w && w.root && w.root.place !== "console") syncRoot();
      else if (w && w.root) post({ t: "widget", ...w.root, tree: w.tree() });
    }
    set(k, v) {
      const all = typeof k === "object" ? k : { [k]: v };
      for (const [n, x] of Object.entries(all)) {
        if (n === "style") this.look.set(x); else this.props[n] = x;
      }
      this.changed();
      return this;
    }
    get(k) { return this.props[k]; }
    getInfo() { return { ...this.props }; }
    tree() {
      return { id: this.id, type: this.type, props: plain(this.props), style: plain(this.look.all), kids: this.kids ? this.kids.items.filter((k) => k instanceof Widget).map((k) => k.tree()) : undefined };
    }
    onChange(f) { this.handlers.push(f); return f; }
    onClick(f) { this.handlers.push(f); return f; }
    unlisten() { this.handlers = []; }
    setValue(v, tell = true) { this.props.value = v; this.changed(); if (tell) this.fire(v); return this; }
    getValue() { return this.props.value; }
    setLabel(v) { return this.set("label", v); }
    getLabel() { return this.props.label; }
    setDisabled(v) { return this.set("disabled", !!v); }
    fire(v) { for (const f of this.handlers) call(f, [v, this]); }
  }
  // An argument list, or one object naming them, as every Earth Engine function takes.
  function named(names, args) {
    const [a] = args;
    if (args.length === 1 && a && typeof a === "object" && !Array.isArray(a) && !isEe(a) && !(a instanceof Widget) && Object.keys(a).every((k) => names.includes(k))) return { ...a };
    const out = {};
    names.forEach((n, i) => { if (args[i] !== undefined) out[n] = args[i]; });
    return out;
  }
  function made(type, names, extra) {
    const f = function (...args) {
      const p = named([...names, "style", "onChange", "onClick"], args);
      const { style, onChange, onClick, ...props } = p;
      const w = new Widget(type, props, style);
      for (const h of [onChange, onClick]) if (h) w.handlers.push(h);
      if (extra) extra(w, props);
      return w;
    };
    return f;
  }
  function panel(...args) {
    const { widgets: kids, layout, style } = named(["widgets", "layout", "style"], args);
    const w = new Widget("panel", { layout: layout || "vertical" }, style);
    const own = () => { w.kids.items.forEach((k) => { if (k instanceof Widget) { k.parent = w; k.root = null; } }); w.changed(); };
    w.kids = new ActiveList([], own);
    w.widgets = () => w.kids;
    w.add = (k) => { w.kids.add(k); return w; };
    w.insert = (i, k) => { w.kids.insert(i, k); return w; };
    w.remove = (k) => w.kids.remove(k);
    w.clear = () => { w.kids.reset([]); return w; };
    w.setLayout = (l) => w.set("layout", l);
    w.kids.reset(kids ? (Array.isArray(kids) ? kids : [kids]) : []);
    return w;
  }

  // ------------------------------------------------------------------ the maps
  class MapView extends Widget {
    constructor(...args) {
      const p = named(["center", "onClick", "style", "zoom", "lon", "lat", "layers", "widgets"], args);
      super("map", {}, p.style);
      this.all = new ActiveList([], () => this.sync());
      this.own = new ActiveList([], () => {
        this.own.items.forEach((w) => { if (w instanceof Widget) { w.parent = null; w.root = { place: "map", id: w.id }; } });
        syncRoot();
      });
      this.view = { ...view };
      this.goes = null;
      this.clicks = [];
      const c = p.center && typeof p.center === "object" ? p.center : p;
      if (Number.isFinite(c.lon) && Number.isFinite(c.lat)) this.setCenter(c.lon, c.lat, c.zoom ?? p.zoom);
      else if (Number.isFinite(p.zoom)) this.setZoom(p.zoom);
      if (p.onClick) this.onClick(p.onClick);
      if (Array.isArray(p.layers)) this.all.reset(p.layers);
      if (Array.isArray(p.widgets)) this.own.reset(p.widgets);
    }
    get shown() { return shownMaps.includes(this); }
    // Its layers as KHGIS has them: those of a map not on show aren't asked for.
    sync() {
      if (!ready) return;
      const now = this.shown ? this.all.items : [];
      for (const l of this.drawn || []) if (!now.includes(l)) { l.sent = false; post({ t: "layerGone", id: l.id }); }
      for (const l of now) if (l instanceof Layer && !l.sent) { l.map = this; l.sent = true; l.send(); }
      this.drawn = now.filter((l) => l instanceof Layer);
    }
    addLayer(...a) {
      if (a[0] === undefined || a[0] === null) throw new Error("Map.addLayer: the object to draw is " + a[0]);
      return this.all.add(new Layer(...a));
    }
    add(x) {
      if (x instanceof Layer) this.all.add(x);
      else if (x instanceof Widget) this.own.add(x);
      return this === Map ? x : this;
    }
    insert(i, x) { return x instanceof Layer ? this.all.insert(i, x) : this.add(x); }
    remove(x) { if (x instanceof Layer) this.all.remove(x); else this.own.remove(x); return x; }
    layers() { return this.all; }
    widgets() { return this.own; }
    clear() { this.all.reset([]); this.own.reset([]); this.unlisten(); return this; }
    // Where it goes, told once it is on show.
    go(m) {
      this.goes = m;
      if (ready && this.shown) { this.goes = null; post({ ...m, map: this.id }); }
      const l = this.linker;
      if (l) for (const o of l.items) if (o !== this && o.view) o.view = { ...o.view, center: this.view.center, zoom: this.view.zoom };
    }
    setCenter(lon, lat, zoom) {
      this.view.center = [lon, lat];
      if (Number.isFinite(zoom)) this.view.zoom = zoom;
      this.go({ t: "center", lon, lat, zoom: Number.isFinite(zoom) ? zoom : null });
      return this;
    }
    setZoom(zoom) { return this.setCenter(this.view.center[0], this.view.center[1], zoom); }
    centerObject(o, zoom, done) {
      if (o && typeof o === "object" && !isEe(o) && "object" in o) ({ object: o, zoom, onComplete: done } = o);
      const g = o instanceof ee.Geometry ? o : o.geometry();
      valueOf(g.bounds(1)).then((b) => {
        const ring = (b.coordinates && b.coordinates[0]) || [];
        const xs = ring.map((c) => c[0]);
        const ys = ring.map((c) => c[1]);
        const box = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
        if (!box.every(Number.isFinite)) throw new Error("the object has no bounds to centre on");
        this.view.center = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2];
        if (Number.isFinite(zoom)) {
          this.view.zoom = zoom;
          this.go({ t: "center", lon: this.view.center[0], lat: this.view.center[1], zoom });
        } else {
          this.go({ t: "fit", box });
        }
        if (done) call(done, []);
      }).catch((e) => post({ t: "error", text: "Map.centerObject: " + said(e) }));
      return this;
    }
    getCenter(asJson) { const c = { lon: this.view.center[0], lat: this.view.center[1] }; return asJson ? c : ee.Geometry.Point([c.lon, c.lat]); }
    getZoom() { return this.view.zoom; }
    getScale() { return this.view.scale; }
    getBounds(asJson) {
      const [w, s, e, n] = this.view.bounds;
      return asJson ? { type: "Polygon", coordinates: [[[w, s], [e, s], [e, n], [w, n], [w, s]]] } : ee.Geometry.Rectangle([w, s, e, n], null, false);
    }
    setOptions(o) {
      const type = typeof o === "string" ? o : (o && (o.mapTypeId || Object.keys((o && o.styles) || {})[0]));
      const all = String(type || "");
      if (!once["base" + all]) { once["base" + all] = true; post({ t: "basemap", type: all }); }
      return this;
    }
    onClick(f) { this.clicks.push(f); syncClicks(); return f; }
    unlisten() { this.clicks = []; syncClicks(); }
    onChangeBounds() { note("bounds", "Map.onChangeBounds isn't followed in KHGIS."); }
    onChangeZoom() {} onChangeCenter() {} onTileLoaded() {} onIdle() {}
    setControlVisibility() { return this; }
    setLocked() { return this; } setGestureHandling() { return this; }
    drawingTools() {
      note("drawing", "Map.drawingTools isn't in KHGIS: draw a layer in KHGIS and use Insert to bring it into the script.");
      const list = new ActiveList([]);
      const me = new Proxy({}, { get: (_, k) => (k === "layers" ? () => list : () => me) });
      return me;
    }
    tree() { return { id: this.id, type: "map" }; }
    // What it is called: the first label put on it.
    label() { return this.own.items.find((w) => w instanceof Widget && w.type === "label" && typeof w.props.value === "string" && w.props.value.trim()); }
  }
  const MOST_MAPS = 4;
  const syncClicks = () => { if (ready) post({ t: "clicks", on: shownMaps.some((m) => m.clicks.length > 0) }); };
  // Maps that move together. One made with `new` or without, as the Code Editor takes it.
  function Linker(maps) {
    const l = new ActiveList([], () => { l.items.forEach((m) => { if (m instanceof MapView) m.linker = l; }); if (ready) layOut(); });
    l.reset(maps instanceof ActiveList ? maps.items : maps || []);
    return l;
  }

  // The script's page: its map alone, until it puts other things there.
  let root = null;
  let Map = null;
  // The maps in a widget, in order, and how the first thing holding two or more sets them out.
  function mapsIn(w) {
    if (w instanceof MapView) return { maps: [w], how: null };
    const kids = (w && w.kids && w.kids.items) || [];
    const found = kids.map(mapsIn).filter((f) => f.maps.length);
    const maps = found.flatMap((f) => f.maps);
    if (found.length < 2) return { maps, how: found.length ? found[0].how : null };
    if (w.split) return { maps, how: found.length === maps.length ? w.split : { arrange: "auto" } };
    const l = w.props.layout;
    const across = String((l && l.direction) || l || "vertical").startsWith("horizontal");
    // Two columns of two: a grid, which is read row by row.
    if (across && found.length === 2 && found.every((f) => f.maps.length === 2 && f.how && f.how.arrange === "rows")) {
      const [[a, b], [c, d]] = found.map((f) => f.maps);
      return { maps: [a, c, b, d], how: { arrange: "auto" } };
    }
    if (found.length < maps.length) return { maps, how: { arrange: "auto" } };
    return { maps, how: { arrange: across ? "columns" : "rows" } };
  }
  let told = "";
  function layOut() {
    if (!ready) return;
    const found = root.items.map(mapsIn).filter((f) => f.maps.length);
    let maps = [...new Set(found.flatMap((f) => f.maps))];
    if (maps.length > MOST_MAPS) {
      note("many", "KHGIS shows four maps at once: the first four are shown.");
      maps = maps.slice(0, MOST_MAPS);
    }
    const how = (found.length === 1 && found[0].how) || { arrange: found.length > 1 ? "columns" : "auto" };
    shownMaps = maps;
    const l = maps[0] && maps[0].linker;
    const linked = maps.length < 2 || !!how.wipe || (!!l && maps.every((m) => l.items.includes(m)));
    const many = maps.length > 1;
    const m = { t: "maps", maps: maps.map((x) => ({ id: x.id, title: (many && x.label() && x.label().props.value) || "" })), arrange: how.wipe ? "wipe" : how.arrange, linked };
    const text = JSON.stringify(m);
    if (text !== told) { told = text; post(m); }
    everyMap.forEach((x) => x.sync());
    for (const x of maps) if (x.goes) { const g = x.goes; x.goes = null; post({ ...g, map: x.id }); }
    syncClicks();
  }
  const everyMap = [];
  // A tree without its maps, which KHGIS shows itself, nor what held only them.
  function pruned(t) {
    if (t.type === "map") return null;
    if (!t.kids) return t;
    const kids = t.kids.map(pruned).filter(Boolean);
    return !kids.length && t.kids.length ? null : { ...t, kids };
  }
  let waiting = false;
  function syncRoot() {
    if (!ready || waiting) return;
    // Told once for all that a script changes in one go.
    waiting = true;
    Promise.resolve().then(() => {
      waiting = false;
      layOut();
      const many = shownMaps.length > 1;
      const over = shownMaps.flatMap((m) => m.own.items.filter((w) => w instanceof Widget && !(many && w === m.label())));
      post({ t: "widgets", place: "map", trees: over.map((w) => pruned(w.tree())).filter(Boolean) });
      post({ t: "widgets", place: "root", trees: root.items.filter((w) => w instanceof Widget).map((w) => pruned(w.tree())).filter(Boolean) });
    });
  }
  function makePage() {
    Map = new MapView();
    everyMap.push(Map);
    root = new ActiveList([], () => {
      root.items.forEach((w) => { if (w instanceof Widget) { w.parent = null; w.root = { place: "root", id: w.id }; } });
      syncRoot();
    });
    root.reset([Map]);
    ui.root.widgets = () => root;
  }

  // ------------------------------------------------------------------ charts
  const COLORS = ["#3366CC", "#DC3912", "#FF9900", "#109618", "#990099", "#0099C6", "#DD4477", "#66AA00", "#B82E2E", "#316395"];
  class Chart extends Widget {
    constructor(type, options) {
      super("chart", {});
      this.chart = { type, options: options || {}, x: [], xKind: "number", series: [] };
      this.names = null;
    }
    tree() { return { id: this.id, type: "chart", chart: this.drawn() }; }
    drawn() {
      const c = this.chart;
      const o = c.options || {};
      const per = (i) => (Array.isArray(o.series) ? o.series[i] : o.series && o.series[i]) || {};
      return {
        type: c.type,
        title: o.title || "",
        hTitle: (o.hAxis && o.hAxis.title) || "",
        vTitle: (o.vAxis && o.vAxis.title) || "",
        vMin: num(o.vAxis && ((o.vAxis.viewWindow && o.vAxis.viewWindow.min) ?? o.vAxis.minValue)),
        vMax: num(o.vAxis && ((o.vAxis.viewWindow && o.vAxis.viewWindow.max) ?? o.vAxis.maxValue)),
        lineWidth: num(o.lineWidth),
        pointSize: num(o.pointSize),
        stacked: !!o.isStacked,
        xKind: c.xKind,
        x: c.x,
        series: c.series.map((s, i) => ({
          name: String((this.names && this.names[i]) ?? per(i).labelInLegend ?? s.name),
          color: per(i).color || (Array.isArray(o.colors) && o.colors[i]) || COLORS[i % COLORS.length],
          type: per(i).type || "",
          values: s.values,
        })),
        error: c.error,
        wait: c.wait,
      };
    }
    setOptions(o) { this.chart.options = o || {}; this.changed(); return this; }
    getOptions() { return this.chart.options; }
    setChartType(t) { this.chart.type = String(t); this.changed(); return this; }
    getChartType() { return this.chart.type; }
    setSeriesNames(n) { this.names = Array.isArray(n) ? n : Object.values(n || {}); this.changed(); return this; }
    setDataTable(t) { table(this, t); this.changed(); return this; }
    setView() { return this; } setDownloadable() { return this; } transform() { return this; }
    fill(work) {
      this.chart.wait = true;
      begin();
      Promise.resolve().then(work).then(
        () => { this.chart.wait = false; this.changed(); end(); },
        (e) => { this.chart.wait = false; this.chart.error = said(e); this.changed(); end(); },
      );
      return this;
    }
    // Rows of {x, name: value}: a line to each name.
    rows(rows, names, xKind) {
      rows = rows.filter((r) => r.x !== null && r.x !== undefined);
      if (xKind !== "text") rows.sort((a, b) => a.x - b.x);
      this.chart.xKind = xKind;
      this.chart.x = rows.map((r) => r.x);
      this.chart.series = names.map((n) => ({ name: n, values: rows.map((r) => num(r[n])) }));
    }
  }
  const num = (v) => (typeof v === "number" && Number.isFinite(v) ? v : null);
  const xKindOf = (xs, prop) => (/^system:time/.test(prop || "") ? "date" : xs.every((x) => typeof x === "number") ? "number" : "text");
  function table(chart, t) {
    if (isEe(t)) {
      chart.fill(async () => table(chart, await valueOf(t)));
      return;
    }
    if (Array.isArray(t) && t.length) {
      const cols = t[0].map((c) => (c && typeof c === "object" ? c.label || c.id || "" : String(c)));
      const rows = t.slice(1);
      const x = rows.map((r) => (r[0] instanceof Date ? r[0].getTime() : r[0]));
      chart.chart.xKind = rows.some((r) => r[0] instanceof Date) || (t[0][0] && t[0][0].type === "date") ? "date" : xKindOf(x);
      chart.chart.x = x;
      chart.chart.series = cols.slice(1).map((n, i) => ({ name: n, values: rows.map((r) => num(r[i + 1])) }));
      return;
    }
    if (t && t.cols && t.rows) {
      const cell = (r, i) => { const c = (r.c || [])[i]; const v = c && typeof c === "object" && "v" in c ? c.v : c; return v instanceof Date ? v.getTime() : v; };
      const x = t.rows.map((r) => cell(r, 0));
      chart.chart.xKind = /date/.test(t.cols[0].type || "") ? "date" : xKindOf(x);
      chart.chart.x = x;
      chart.chart.series = t.cols.slice(1).map((c, i) => ({ name: c.label || c.id || "", values: t.rows.map((r) => num(cell(r, i + 1))) }));
    }
  }
  const props = (fc) => fc.features.map((f) => f.properties || {});
  const shape = (r) => (r === undefined || r === null ? undefined : r instanceof ee.Feature || r instanceof ee.FeatureCollection ? r.geometry() : r);
  function ChartOf(...args) {
    const { dataTable, chartType, options } = named(["dataTable", "chartType", "options", "view", "downloadable"], args);
    const c = new Chart(chartType || "LineChart", options);
    if (dataTable) table(c, dataTable);
    return c;
  }
  ChartOf.image = {
    series(...a) {
      const p = named(["imageCollection", "region", "reducer", "scale", "xProperty"], a);
      const xp = p.xProperty || "system:time_start";
      const c = new Chart("LineChart");
      return c.fill(async () => {
        const ic = ee.ImageCollection(p.imageCollection);
        const reducer = p.reducer || ee.Reducer.mean();
        const fc = ee.FeatureCollection(ic.map((i) => {
          i = ee.Image(i);
          return ee.Feature(null, i.reduceRegion({ reducer, geometry: shape(p.region), scale: p.scale, maxPixels: 1e9, bestEffort: !p.scale })).set("__x", i.get(xp));
        }).filter(ee.Filter.notNull(["__x"])));
        const [names, got] = await Promise.all([valueOf(ee.Image(ic.first()).bandNames()), valueOf(fc)]);
        const rows = props(got).map((q) => ({ ...q, x: q.__x }));
        // A reducer of several outputs names them band_output.
        const found = Object.keys(rows.reduce((s, r) => Object.assign(s, r), {})).filter((k) => k !== "x" && k !== "__x");
        const bands = names.filter((n) => found.includes(n));
        c.rows(rows, bands.length ? bands : found.sort(), xKindOf(rows.map((r) => r.x), xp));
      });
    },
    seriesByRegion(...a) {
      const p = named(["imageCollection", "regions", "reducer", "band", "scale", "xProperty", "seriesProperty"], a);
      const xp = p.xProperty || "system:time_start";
      const sp = p.seriesProperty || "system:index";
      const c = new Chart("LineChart");
      return c.fill(async () => {
        const ic = ee.ImageCollection(p.imageCollection);
        const regions = p.regions instanceof ee.FeatureCollection ? p.regions : ee.FeatureCollection(p.regions);
        const one = (i) => (p.band === undefined ? ee.Image(i).select(0) : ee.Image(i).select([p.band]));
        const named2 = regions.map((f) => ee.Feature(ee.Feature(f).geometry(), { __s: ee.Feature(f).get(sp) }));
        const all = ic.map((i) => one(i).rename(["v"]).reduceRegions({ collection: named2, reducer: (p.reducer || ee.Reducer.mean()).setOutputs(["v"]), scale: p.scale })
          .map((f) => ee.Feature(null, { v: ee.Feature(f).get("v"), s: ee.Feature(f).get("__s"), x: ee.Image(i).get(xp) }))).flatten();
        const got = props(await valueOf(ee.FeatureCollection(all).limit(PRINT_LIMIT)));
        const names = [...new Set(got.map((q) => String(q.s)))];
        const by = new self.Map();
        for (const q of got) { if (!by.has(q.x)) by.set(q.x, { x: q.x }); by.get(q.x)[String(q.s)] = q.v; }
        c.rows([...by.values()], names, xKindOf([...by.keys()], xp));
      });
    },
    doySeries(...a) {
      const p = named(["imageCollection", "region", "regionReducer", "scale", "yearReducer", "startDay", "endDay"], a);
      const c = new Chart("LineChart");
      return c.fill(async () => {
        const ic = ee.ImageCollection(p.imageCollection);
        const first = p.startDay || 1;
        const last = p.endDay || 366;
        const fc = ic.map((i) => ee.Feature(null, ee.Image(i).reduceRegion({ reducer: p.regionReducer || ee.Reducer.mean(), geometry: shape(p.region), scale: p.scale, maxPixels: 1e9, bestEffort: !p.scale })).set("__x", ee.Image(i).date().getRelative("day", "year").add(1)));
        const [names, got] = await Promise.all([valueOf(ee.Image(ic.first()).bandNames()), valueOf(ee.FeatureCollection(fc))]);
        const days = new self.Map();
        for (const q of props(got)) { if (q.__x < first || q.__x > last) continue; if (!days.has(q.__x)) days.set(q.__x, []); days.get(q.__x).push(q); }
        const mean = (list, n) => { const v = list.map((q) => q[n]).filter((x) => num(x) !== null); return v.length ? v.reduce((s, x) => s + x, 0) / v.length : null; };
        c.rows([...days].map(([x, list]) => Object.assign({ x }, ...names.map((n) => ({ [n]: mean(list, n) })))), names, "number");
      });
    },
    histogram(...a) {
      const p = named(["image", "region", "scale", "maxBuckets", "minBucketWidth", "maxRaw", "maxPixels"], a);
      const c = new Chart("Histogram");
      return c.fill(async () => {
        const got = await valueOf(ee.Image(p.image).reduceRegion({ reducer: ee.Reducer.histogram(p.maxBuckets || 256, p.minBucketWidth, p.maxRaw), geometry: shape(p.region), scale: p.scale, maxPixels: p.maxPixels || 1e9, bestEffort: true }));
        const names = Object.keys(got).filter((k) => got[k] && got[k].bucketMeans);
        const by = new self.Map();
        for (const n of names) got[n].bucketMeans.forEach((x, i) => { if (!by.has(x)) by.set(x, { x }); by.get(x)[n] = got[n].histogram[i]; });
        c.rows([...by.values()], names, "number");
      });
    },
    byRegion(...a) {
      const p = named(["image", "regions", "reducer", "scale", "xProperty"], a);
      const xp = p.xProperty || "system:index";
      const c = new Chart("ColumnChart");
      return c.fill(async () => {
        const im = ee.Image(p.image);
        const fc = im.reduceRegions({ collection: ee.FeatureCollection(p.regions), reducer: p.reducer || ee.Reducer.mean(), scale: p.scale }).map((f) => ee.Feature(null, ee.Feature(f).toDictionary()).set("__x", ee.Feature(f).get(xp)));
        const [names, got] = await Promise.all([valueOf(im.bandNames()), valueOf(ee.FeatureCollection(fc).limit(PRINT_LIMIT))]);
        const rows = props(got).map((q) => ({ ...q, x: q.__x }));
        const keys = names.filter((n) => rows.some((r) => n in r));
        c.rows(rows, keys.length ? keys : Object.keys(rows[0] || {}).filter((k) => ["mean", "sum", "median", "min", "max", "first", "count"].includes(k)), xKindOf(rows.map((r) => r.x)));
      });
    },
    byClass(...a) {
      const p = named(["image", "classBand", "region", "reducer", "scale", "classLabels", "xLabels"], a);
      const c = new Chart("LineChart");
      return c.fill(async () => {
        const im = ee.Image(p.image);
        const others = await valueOf(im.bandNames());
        const cls = typeof p.classBand === "number" ? others[p.classBand] : p.classBand || others[0];
        const bands = others.filter((n) => n !== cls);
        const got = await valueOf(im.select(bands).addBands(im.select([cls])).reduceRegion({ reducer: (p.reducer || ee.Reducer.mean()).repeat(bands.length).group({ groupField: bands.length, groupName: "class" }), geometry: shape(p.region), scale: p.scale, maxPixels: 1e9, bestEffort: !p.scale }));
        const groups = got.groups || [];
        const label = (g) => String((p.classLabels && p.classLabels[g.class]) ?? g.class);
        const value = (g, i) => { const k = Object.keys(g).find((n) => n !== "class"); const v = g[k]; return Array.isArray(v) ? v[i] : v; };
        const xs = p.xLabels && !isEe(p.xLabels) ? p.xLabels : bands;
        c.rows(bands.map((_, i) => Object.assign({ x: xs[i] ?? bands[i] }, ...groups.map((g) => ({ [label(g)]: value(g, i) })))), groups.map(label), xKindOf(xs));
      });
    },
    regions(...a) {
      const p = named(["image", "regions", "reducer", "scale", "seriesProperty", "xLabels"], a);
      const sp = p.seriesProperty || "system:index";
      const c = new Chart("LineChart");
      return c.fill(async () => {
        const im = ee.Image(p.image);
        const fc = im.reduceRegions({ collection: ee.FeatureCollection(p.regions), reducer: p.reducer || ee.Reducer.mean(), scale: p.scale }).map((f) => ee.Feature(null, ee.Feature(f).toDictionary()).set("__s", ee.Feature(f).get(sp)));
        const [bands, got] = await Promise.all([valueOf(im.bandNames()), valueOf(ee.FeatureCollection(fc).limit(500))]);
        const list = props(got);
        const xs = p.xLabels && !isEe(p.xLabels) ? p.xLabels : bands;
        c.rows(bands.map((b, i) => Object.assign({ x: xs[i] ?? b }, ...list.map((q) => ({ [String(q.__s)]: q[b] })))), list.map((q) => String(q.__s)), xKindOf(xs));
      });
    },
  };
  const listed = (v) => (v === undefined ? undefined : Array.isArray(v) ? v : [v]);
  const table2 = async (fc) => props(await valueOf(ee.FeatureCollection(fc).map((f) => ee.Feature(null, ee.Feature(f).toDictionary()).set("system:index", ee.Feature(f).get("system:index"))).limit(PRINT_LIMIT)));
  ChartOf.feature = {
    byFeature(...a) {
      const p = named(["features", "xProperty", "yProperties"], a);
      const xp = p.xProperty || "system:index";
      const c = new Chart("ColumnChart");
      return c.fill(async () => {
        const rows = (await table2(p.features)).map((q) => ({ ...q, x: q[xp] }));
        const ys = isEe(p.yProperties) ? await valueOf(p.yProperties) : listed(p.yProperties);
        const all = ys || Object.keys(rows[0] || {}).filter((k) => k !== "x" && k !== xp && typeof rows[0][k] === "number");
        c.rows(rows, all, xKindOf(rows.map((r) => r.x), xp));
      });
    },
    byProperty(...a) {
      const p = named(["features", "xProperties", "seriesProperty"], a);
      const sp = p.seriesProperty || "system:index";
      const c = new Chart("ColumnChart");
      return c.fill(async () => {
        const rows = await table2(p.features);
        let keys = isEe(p.xProperties) ? await valueOf(p.xProperties) : p.xProperties;
        const labels = keys && !Array.isArray(keys) ? keys : null;
        keys = labels ? Object.keys(labels) : keys || Object.keys(rows[0] || {}).filter((k) => k !== sp && typeof rows[0][k] === "number");
        const xs = keys.map((k) => (labels ? labels[k] : /^-?[\d.]+$/.test(k) ? Number(k) : k));
        c.rows(keys.map((k, i) => Object.assign({ x: xs[i] }, ...rows.map((q) => ({ [String(q[sp])]: q[k] })))), rows.map((q) => String(q[sp])), xKindOf(xs));
      });
    },
    groups(...a) {
      const p = named(["features", "xProperty", "yProperty", "seriesProperty"], a);
      const c = new Chart("ScatterChart");
      return c.fill(async () => {
        const rows = await table2(p.features);
        const names = [...new Set(rows.map((q) => String(q[p.seriesProperty])))];
        c.rows(rows.map((q) => ({ x: q[p.xProperty], [String(q[p.seriesProperty])]: q[p.yProperty] })), names, xKindOf(rows.map((q) => q[p.xProperty]), p.xProperty));
      });
    },
    histogram(...a) {
      const p = named(["features", "property", "maxBuckets", "minBucketWidth", "maxRaw"], a);
      const c = new Chart("Histogram");
      return c.fill(async () => {
        const got = await valueOf(ee.FeatureCollection(p.features).reduceColumns(ee.Reducer.histogram(p.maxBuckets || 64, p.minBucketWidth, p.maxRaw), [p.property]));
        const h = got.histogram || {};
        if (h.bucketMeans) c.rows(h.bucketMeans.map((x, i) => ({ x, [p.property]: h.histogram[i] })), [p.property], "number");
        else c.rows(Object.entries(h).map(([x, v]) => ({ x, [p.property]: v })), [p.property], "text");
      });
    },
  };
  ChartOf.array = {
    values(...a) {
      const p = named(["array", "axis", "xLabels"], a);
      const c = new Chart("ScatterChart");
      return c.fill(async () => {
        const got = isEe(p.array) ? await valueOf(ee.Array(p.array).toList ? ee.Array(p.array) : p.array) : p.array;
        const xs = p.xLabels === undefined ? null : isEe(p.xLabels) ? await valueOf(p.xLabels) : p.xLabels;
        const flat = Array.isArray(got[0]) ? got : got.map((v) => [v]);
        const rows = p.axis === 1 ? flat[0].map((_, j) => flat.map((r) => r[j])) : flat;
        c.rows(rows.map((r, i) => Object.assign({ x: xs ? xs[i] : i }, ...r.map((v, j) => ({ ["Series " + (j + 1)]: v })))), (rows[0] || []).map((_, j) => "Series " + (j + 1)), xKindOf(xs || [0]));
      });
    },
  };

  const ui = {
    Label: made("label", ["value", "style", "targetUrl", "imageUrl"], (w) => { w.setUrl = (u) => w.set("targetUrl", u); }),
    Button: made("button", ["label", "onClick", "disabled", "style", "imageUrl"]),
    Checkbox: made("checkbox", ["label", "value", "onChange", "disabled", "style"]),
    Slider: made("slider", ["min", "max", "value", "step", "onChange", "direction", "disabled", "style"], (w, p) => {
      w.props = { min: 0, max: 1, step: 0.01, ...p };
      if (w.props.value === undefined) w.props.value = w.props.min;
      w.setMin = (v) => w.set("min", v); w.setMax = (v) => w.set("max", v); w.setStep = (v) => w.set("step", v);
    }),
    Select: made("select", ["items", "placeholder", "value", "onChange", "disabled", "style"], (w, p) => {
      const list = new ActiveList(p.items || [], () => w.changed());
      w.items = () => list;
      const was = w.tree.bind(w);
      w.tree = () => { const t = was(); t.props.items = plain(list.items); return t; };
      w.setPlaceholder = (v) => w.set("placeholder", v);
    }),
    Textbox: made("textbox", ["placeholder", "value", "onChange", "disabled", "style"]),
    DateSlider: made("date", ["start", "end", "value", "period", "onChange", "disabled", "style"]),
    Thumbnail: made("thumbnail", ["image", "params", "onClick", "style"], (w, p) => {
      delete w.props.image;
      if (!p.image) return;
      begin();
      try {
        const got = (url, err) => { w.props.url = url || ""; w.props.error = err || ""; w.changed(); end(); };
        if (p.image instanceof ee.ImageCollection) p.image.getVideoThumbURL({ dimensions: 320, format: "gif", ...(p.params || {}) }, got);
        else ee.Image(p.image).getThumbURL({ dimensions: 320, ...(p.params || {}) }, got);
      } catch (e) { w.props.error = said(e); end(); }
    }),
    Panel: panel,
    Chart: ChartOf,
    Map: Object.assign(function (...a) { const m = new MapView(...a); everyMap.push(m); return m; }, { Layer: function (...a) { return new Layer(...a); }, Linker, CloudStorageLayer() { return null; } }),
    SplitPanel(...a) {
      const p = named(["firstPanel", "secondPanel", "orientation", "wipe", "style"], a);
      const w = panel([p.firstPanel, p.secondPanel].filter((x) => x instanceof Widget), null, p.style);
      const how = () => { w.split = { arrange: String(p.orientation || "horizontal") === "vertical" ? "rows" : "columns", wipe: !!p.wipe }; };
      how();
      const put = (i, x) => { if (i < w.kids.items.length) w.kids.set(i, x); else w.kids.add(x); return w; };
      w.getPanel = (i) => w.kids.items[i];
      w.getFirstPanel = () => w.kids.items[0];
      w.getSecondPanel = () => w.kids.items[1];
      w.setPanel = put;
      w.setFirstPanel = (x) => put(0, x);
      w.setSecondPanel = (x) => put(1, x);
      w.getOrientation = () => p.orientation || "horizontal";
      w.setOrientation = (o) => { p.orientation = o; how(); w.changed(); return w; };
      w.getWipe = () => !!p.wipe;
      w.setWipe = (v) => { p.wipe = v; how(); w.changed(); return w; };
      return w;
    },
    data: { ActiveList: function (x) { return new ActiveList(x); }, ActiveDictionary: function (x) { return new Style(() => {}, x); } },
    root: {
      add: (w) => root.add(w),
      insert: (i, w) => root.insert(Math.min(i, root.items.length), w),
      remove: (w) => root.remove(w),
      clear() { root.reset([]); },
      widgets: () => root,
      setLayout() {}, setKeyHandler() {}, onResize() {}, style: () => new Style(() => {}),
    },
    url: { get: (k, d) => d, set() {}, getInfo: () => ({}) },
    util: {
      debounce(f, ms) { let t = null; return (...a) => { clearTimeout(t); t = setTimeout(() => call(f, a), ms || 100); }; },
      throttle(f, ms) { let last = 0; return (...a) => { const now = Date.now(); if (now - last > (ms || 100)) { last = now; call(f, a); } }; },
      setTimeout: (f, ms) => setTimeout(() => call(f, []), ms), clearTimeout: (t) => clearTimeout(t),
      setInterval: (f, ms) => setInterval(() => call(f, []), Math.max(ms || 0, 50)), clear: (t) => { clearTimeout(t); clearInterval(t); },
      rateLimit: (f) => f, getCurrentPosition(ok, no) { if (no) call(no, ["not available in KHGIS"]); },
    },
  };
  const flow = (d) => d || "horizontal";
  ui.Panel.Layout = { flow, Flow: flow, absolute: () => "absolute", Absolute: () => "absolute", border: () => "vertical", Border: () => "vertical" };
  ui.Key = {};

  // ------------------------------------------------------------------ exports
  const tasks = new self.Map();
  function exporter(what, where) {
    const names = {
      image: { toDrive: ["image", "description", "folder", "fileNamePrefix", "dimensions", "region", "scale", "crs", "crsTransform", "maxPixels", "shardSize", "fileDimensions", "skipEmptyTiles", "fileFormat", "formatOptions"], toAsset: ["image", "description", "assetId", "pyramidingPolicy", "dimensions", "region", "scale", "crs", "crsTransform", "maxPixels"], toCloudStorage: ["image", "description", "bucket", "fileNamePrefix", "dimensions", "region", "scale", "crs", "crsTransform", "maxPixels"] },
      table: { toDrive: ["collection", "description", "folder", "fileNamePrefix", "fileFormat", "selectors", "maxVertices"], toAsset: ["collection", "description", "assetId", "maxVertices"], toCloudStorage: ["collection", "description", "bucket", "fileNamePrefix", "fileFormat", "selectors", "maxVertices"] },
      video: { toDrive: ["collection", "description", "folder", "fileNamePrefix", "framesPerSecond", "dimensions", "region", "scale", "crs", "crsTransform", "maxPixels", "maxFrames"], toCloudStorage: ["collection", "description", "bucket", "fileNamePrefix", "framesPerSecond", "dimensions", "region", "scale"] },
    }[what][where];
    return (...a) => {
      const p = named(names, a);
      const id = ++ids;
      tasks.set(id, { what, where, p });
      post({ t: "task", id, what, where, name: p.description || "myExport", detail: { scale: p.scale, crs: p.crs, folder: p.folder, assetId: p.assetId, bucket: p.bucket, fileFormat: p.fileFormat } });
    };
  }
  const Export = {
    image: { toDrive: exporter("image", "toDrive"), toAsset: exporter("image", "toAsset"), toCloudStorage: exporter("image", "toCloudStorage") },
    table: { toDrive: exporter("table", "toDrive"), toAsset: exporter("table", "toAsset"), toCloudStorage: exporter("table", "toCloudStorage") },
    video: { toDrive: exporter("video", "toDrive"), toCloudStorage: exporter("video", "toCloudStorage") },
    map: { toCloudStorage() { note("exmap", "Export.map isn't in KHGIS."); } },
  };
  // Starts it on Earth Engine, as the Code Editor's Run does.
  function runTask(id) {
    const k = tasks.get(id);
    if (!k) return;
    const state = (s, more) => post({ t: "taskState", id, state: s, ...more });
    try {
      state("STARTING");
      const task = ee.batch.Export[k.what][k.where](k.p);
      task.start(() => {
        state("READY", { task: task.id });
        const look = () => ee.data.getTaskStatus(task.id, (s, err) => {
          const one = Array.isArray(s) ? s[0] : s;
          if (err || !one) return state("FAILED", { error: said(err || "no status") });
          state(one.state, { error: one.error_message || "" });
          if (!["COMPLETED", "FAILED", "CANCELLED", "CANCEL_REQUESTED"].includes(one.state)) later(look, 10000);
          return null;
        });
        later(look, 5000);
      }, (err) => state("FAILED", { error: said(err) }));
    } catch (e) {
      state("FAILED", { error: said(e) });
    }
  }
  // Brings it into KHGIS instead: an image as a GeoTIFF, a table as features.
  function fetchTask(id) {
    const k = tasks.get(id);
    if (!k) return;
    const name = k.p.description || "myExport";
    const failed = (e) => post({ t: "taskState", id, state: "FAILED", error: said(e) });
    post({ t: "taskState", id, state: "FETCHING" });
    try {
      if (k.what === "image") {
        const p = { name, format: "GEO_TIFF", filePerBand: false };
        if (k.p.region) p.region = shape(k.p.region);
        for (const n of ["scale", "crs", "crsTransform", "dimensions"]) if (k.p[n] !== undefined) p[n] = k.p[n];
        ee.Image(k.p.image).getDownloadURL(p, (url, err) => (err || !url ? failed(err || "no link") : post({ t: "file", id, name, url })));
      } else if (k.what === "table") {
        let fc = ee.FeatureCollection(k.p.collection);
        if (k.p.selectors) fc = fc.select(k.p.selectors);
        valueOf(fc.limit(PRINT_LIMIT)).then((v) => post({ t: "features", id, name, geojson: JSON.stringify(v), more: v.features.length >= PRINT_LIMIT }), failed);
      } else {
        failed("a video can't be shown on the map");
      }
    } catch (e) {
      failed(e);
    }
  }

  // ------------------------------------------------------------------ the inspector
  function inspect(lon, lat, scale, n) {
    const point = ee.Geometry.Point([lon, lat]);
    const many = shownMaps.length > 1;
    const list = shownMaps.flatMap((m, k) => m.all.items.map((l) => [l, many ? `${(m.label() && m.label().props.value) || "Map " + (k + 1)}: ${l.title}` : l.title]));
    for (const [l, name] of list) {
      if (!l.on) continue;
      const tell = (more) => post({ t: "inspected", n, id: l.id, name, ...more });
      try {
        const o = l.object;
        if (o instanceof ee.Image || o instanceof ee.ImageCollection) {
          const im = o instanceof ee.Image ? o : o.mosaic();
          valueOf(im.reduceRegion({ reducer: ee.Reducer.first(), geometry: point, scale, bestEffort: true })).then((v) => tell({ value: plain(v) }), (e) => tell({ error: said(e) }));
        } else {
          let fc = o;
          if (o instanceof ee.Geometry) fc = ee.FeatureCollection([ee.Feature(o)]);
          else if (o instanceof ee.Feature) fc = ee.FeatureCollection([o]);
          valueOf(ee.FeatureCollection(fc).filterBounds(point.buffer(scale * 4)).limit(20).map((f) => ee.Feature(null, ee.Feature(f).toDictionary()))).then((v) => tell({ value: plain(v.features.map((f) => f.properties)) }), (e) => tell({ error: said(e) }));
        }
      } catch (e) {
        tell({ error: said(e) });
      }
    }
  }

  // ------------------------------------------------------------------ running
  let offset = 0;
  // Where in the script an error came from: its line, as the browser's trace tells it.
  function lineOf(e) {
    const m = /khgis-script\.js:(\d+)/.exec((e && e.stack) || "");
    return m ? Math.max(1, Number(m[1]) - offset) : null;
  }
  // A script that doesn't parse has no trace: its first lines are read until they fail as it does.
  function badLine(code, e) {
    const lines = code.split("\n");
    if (lines.length > 4000) return null;
    for (let n = 1; n <= lines.length; n += 1) {
      try {
        (0, eval)(`(function(){${lines.slice(0, n).join("\n")}\n`);
      } catch (x) {
        if (x.message === e.message && !/end of input|missing \)|Unterminated template/i.test(x.message)) return n;
      }
    }
    return lines.length;
  }
  function failed(e) { post({ t: "error", text: said(e), line: lineOf(e) }); }
  function call(f, args) {
    try { f(...args); } catch (e) { failed(e); }
  }
  // What a worker could reach besides Earth Engine. (A script is the user's own or one they were
  // given: it can't read what else this site keeps in the browser.)
  function close() {
    const gone = ["fetch", "indexedDB", "caches", "WebSocket", "WebTransport", "EventSource", "importScripts", "Worker", "SharedWorker", "BroadcastChannel", "RTCPeerConnection", "FileReaderSync", "navigator", "cookieStore", "FontFace", "postMessage", "localStorage", "sessionStorage"];
    for (let o = self; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) {
      for (const n of gone) {
        if (Object.prototype.hasOwnProperty.call(o, n)) {
          try { Object.defineProperty(o, n, { value: undefined, configurable: false, writable: false }); } catch (_) { try { delete o[n]; } catch (__) { /* kept by the browser */ } }
        }
      }
    }
  }

  function start(m) {
    bridge = m.bridge || null;
    if (m.view) view = m.view;
    makePage();
    self.XMLHttpRequest = Xhr;
    // The client looks for a page.
    self.window = self;
    ee = (0, eval)(`(function(){var module={exports:{}},exports=module.exports;${m.client}\n;return module.exports;})()`);
    // Where it puts what Earth Engine lists (ee.Reducer, ee.Filter and the rest).
    self.ee = ee;
    close();
    ee.data.setUserAgent && ee.data.setUserAgent("KHGIS");
    if (m.token) ee.data.setAuthToken("", "Bearer", m.token, 3600, [], undefined, false, true);
    // The script needs no look at the sign-in.
    ee.data.getAuthToken = () => null;
    ee.data.setDeadline(300000);
    post({ t: "status", text: "connecting" });
    const go = () => {
      post({ t: "status", text: "running" });
      const names = ["ee", "Map", "print", "ui", "Chart", "Export", "require", "exports", "alert", "confirm", "prompt", "console"];
      const quiet = { log: print, info: print, warn: print, error: print };
      const values = [ee, Map, print, ui, ChartOf, Export, (path) => { throw new Error(`require('${path}'): scripts kept in Earth Engine's repositories can't be read from KHGIS; paste the module's code into the script`); }, {}, print, () => true, () => null, quiet];
      try {
        const head = `(function(${names.join(",")}){`;
        offset = 1;
        const f = (0, eval)(`${head}\n${m.code}\n})\n//# sourceURL=khgis-script.js`);
        f(...values);
      } catch (e) {
        if (e instanceof SyntaxError && !lineOf(e)) post({ t: "error", text: said(e), line: badLine(m.code, e) });
        else failed(e);
      }
      // All it asked for at once, the maps first.
      ready = true;
      begin();
      syncRoot();
      Promise.resolve().then(() => { ran = true; end(); });
    };
    ee.initialize(m.base || null, TILES, go, (e) => post({ t: "failed", text: said(e) }), null, m.project || null);
  }

  self.onmessage = (ev) => {
    const m = ev.data;
    if (m.t === "start") {
      try { start(m); } catch (e) { post({ t: "failed", text: said(e) }); }
    } else if (m.t === "view") {
      view = m.view;
    } else if (m.t === "inspect") {
      inspect(m.lon, m.lat, m.scale, m.n);
    } else if (m.t === "click") {
      const at = shownMaps.find((x) => x.id === m.map) || shownMaps[0];
      for (const f of (at && at.clicks) || []) call(f, [{ lon: m.lon, lat: m.lat }]);
    } else if (m.t === "event") {
      const w = widgets.get(m.id);
      if (!w) return;
      if (w.type !== "button") w.props.value = m.value;
      w.fire(w.type === "button" ? w : m.value);
    } else if (m.t === "runTask") {
      runTask(m.id);
    } else if (m.t === "fetchTask") {
      fetchTask(m.id);
    }
  };
  self.onerror = (e) => { post({ t: "error", text: String(e.message || e) }); return true; };
  self.addEventListener("unhandledrejection", (e) => { failed(e.reason); e.preventDefault(); });
})();
