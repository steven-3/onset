import Foundation

/// The page inside the keyboard's hidden web view. It opens the microphone, turns the sound into
/// 16 kHz mono and hands it over in pieces of 50 ms. It never loads anything: `address` does not
/// exist, the policy forbids every request, and `WebMicrophone` refuses every navigation.
nonisolated enum WebMicrophonePage {
    static let host = "keyboard.onset.invalid"
    /// Browsers offer the microphone to https pages only.
    static let address = URL(string: "https://\(host)/")!
    /// The name the page sends its messages to.
    static let messages = "onset"

    static func html(nonce: String = UUID().uuidString) -> String {
        """
        <!doctype html>
        <meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy"
              content="default-src 'none'; script-src 'nonce-\(nonce)' blob:">
        <script type="text/plain" id="tap">\(tap)</script>
        <script nonce="\(nonce)">\(page)</script>
        """
    }

    /// Runs on the page's audio thread. Lowers the sample rate with a windowed sinc filter, so that
    /// sound above 8 kHz is removed and does not fold back into the speech.
    private static let tap = """
    const rate = 16000, piece = 800, steps = 256

    class Tap extends AudioWorkletProcessor {
      constructor() {
        super()
        this.step = sampleRate / rate
        const cutoff = 0.46 * Math.min(1, 1 / this.step)
        this.reach = Math.ceil(16 * Math.max(1, this.step))
        this.filter = new Float32Array(this.reach * steps + 1)
        for (let i = 0; i < this.filter.length; i++) {
          const x = i / steps, turn = 2 * Math.PI * cutoff * x
          const sinc = i ? Math.sin(turn) / (Math.PI * x) : 2 * cutoff
          this.filter[i] = sinc * (0.5 + 0.5 * Math.cos(Math.PI * x / this.reach))
        }
        this.held = new Float32Array(4 * this.reach + 1024)
        this.count = this.reach
        this.at = this.reach
        this.out = new Int16Array(piece)
        this.filled = 0
        this.isWaiting = true
        this.skipped = 0
        this.port.onmessage = () => { this.send(); this.port.postMessage(null) }
      }

      process([input]) {
        const sound = input[0]
        if (!sound) return true
        // The page hears zeros until the microphone has started. They are not speech and not yet
        // listening. After half a second they pass, and whoever listens can tell that it is dead.
        if (this.isWaiting) {
          this.skipped += sound.length
          if (this.skipped < sampleRate / 2 && sound.every(value => value === 0)) return true
          this.isWaiting = false
        }
        this.held.set(sound, this.count)
        this.count += sound.length
        while (this.at + this.reach < this.count) {
          this.put(this.sample())
          this.at += this.step
        }
        const used = Math.floor(this.at) - this.reach
        if (used > 0) {
          this.held.copyWithin(0, used, this.count)
          this.count -= used
          this.at -= used
        }
        return true
      }

      sample() {
        let sum = 0
        const last = Math.floor(this.at + this.reach)
        for (let i = Math.ceil(this.at - this.reach); i <= last; i++) {
          sum += this.held[i] * this.filter[Math.round(Math.abs(i - this.at) * steps)]
        }
        return sum
      }

      put(value) {
        this.out[this.filled++] = Math.max(-32768, Math.min(32767, Math.round(value * 32767)))
        if (this.filled === piece) this.send()
      }

      send() {
        if (!this.filled) return
        this.port.postMessage(this.out.slice(0, this.filled))
        this.filled = 0
      }
    }
    registerProcessor("tap", Tap)
    """

    private static let page = """
    const native = webkit.messageHandlers.\(messages)
    let live = null
    let closing = null
    let lastBeat = 0

    const within = (time, work) =>
      Promise.race([Promise.resolve(work).catch(() => {}), new Promise(done => setTimeout(done, time))])

    // The iPhone's own microphone has the name of the device in it: "iPhone-Mikrofon", "Micro de l’iPhone".
    const isOwn = label => /iPhone|iPad/.test(label)

    // Returns when each part was ready, in milliseconds, or the name of what went wrong. `own` is what
    // `findOwn` found.
    async function openMicrophone(run, own) {
      const began = performance.now(), since = () => performance.now() - began
      if (!navigator.mediaDevices || !window.AudioWorkletNode) return { problem: "Unsupported" }
      // Not for one that iOS never opened.
      await within(500, closeMicrophone())
      const state = { run, tracks: [], over: false }
      live = state
      lastBeat = performance.now()
      try {
        // Echo cancellation is off because it is the voice processing unit: it starts slower, turns
        // other apps' sound down, and there is no far end to cancel. Apple's recognizer was made
        // for the plain microphone. WebKit ignores the other two and records without gain control
        // either way. `Leveler` makes up for that.
        // WebKit lets iOS take the microphone of a Bluetooth headset. That changes the headset to its
        // call profile, which takes a second or more and spoils the sound of the app underneath. Only
        // a wish: without that microphone any other will do.
        state.asking = navigator.mediaDevices.getUserMedia({
          audio: { channelCount: 1, echoCancellation: false, noiseSuppression: false,
                   autoGainControl: false, ...(own && { deviceId: own }) }
        }).then(stream => {
          state.microphone = since()
          state.tracks = stream.getTracks()
          // Stop came long ago, and `close` waits no longer.
          if (state.isClosed) state.tracks.forEach(track => track.stop())
          return stream
        })
        const [stream] = await Promise.all([
          state.asking, prepare(state).then(() => { state.outlet = since() })
        ])
        if (state.over) return { problem: "AbortError" }
        for (const track of state.tracks) {
          track.onended = () => end(state)
          track.onmute = () => setTimeout(() => { if (track.muted) end(state) }, 500)
        }
        state.source = state.context.createMediaStreamSource(stream)
        state.source.connect(state.tap).connect(state.context.destination)
        await state.context.resume()
        state.context.onstatechange = () => { if (state.context.state !== "running") end(state) }
        state.watch = setInterval(() => checkBeat(state), 250)
        // Later: now it would hold up the first words.
        if (!own) setTimeout(() => { if (!state.over) findOwn() }, 1000)
        return { problem: "", microphone: state.microphone, outlet: state.outlet,
                 isOwn: isOwn(state.tracks[0]?.label) }
      } catch (error) {
        if (live === state) await closeMicrophone()
        return { problem: error.name || "Error" }
      }
    }

    // WebKit names the microphones only to a page that has had one, so the first dictation cannot ask
    // for a certain one.
    async function findOwn() {
      const devices = await navigator.mediaDevices.enumerateDevices?.() ?? []
      const found = devices.find(device => device.kind === "audioinput" && isOwn(device.label))
      if (found?.deviceId) native.postMessage({ own: found.deviceId })
    }

    // The audio context is made here and not ahead: an idle one already changes the phone's audio
    // settings. It is ready before the microphone is.
    async function prepare(state) {
      state.context = new AudioContext({ latencyHint: "interactive" })
      const source = document.getElementById("tap").textContent
      const address = URL.createObjectURL(new Blob([source], { type: "text/javascript" }))
      await state.context.audioWorklet.addModule(address)
      URL.revokeObjectURL(address)
      if (state.over) return
      // The output stays silent. Without one the audio thread does not run.
      state.tap = new AudioWorkletNode(state.context, "tap",
        { channelCount: 1, channelCountMode: "explicit", outputChannelCount: [1] })
      state.tap.port.onmessage = ({ data }) => {
        if (!data) return state.flushed?.()
        native.postMessage({ run: state.run, sound: new Uint8Array(data.buffer).toBase64() })
        checkBeat(state)
      }
    }

    // Done when iOS has the sound back and the app underneath can play again.
    function closeMicrophone() {
      const state = live
      if (state) {
        live = null
        state.over = true
        clearInterval(state.watch)
        closing = close(state)
      }
      return closing
    }

    // The microphone first and the context last: closing the context is what makes WebKit give up the
    // phone's sound. A page that goes away without it can keep the sound, and the app underneath stays
    // silent.
    async function close(state) {
      state.tracks.forEach(track => track.stop())
      if (state.source) {
        // The piece that is not full yet holds the end of the last word.
        await within(200, new Promise(done => {
          state.flushed = done
          state.tap.port.postMessage(null)
        }))
      } else if (state.asking && !state.tracks.length) {
        // iOS is still opening the microphone, and takes the sound for it. WebKit only knows that it has
        // something to give back once a context has run beside it.
        await within(3000, state.asking)
        if (state.tracks.length) await within(300, state.context?.resume())
        state.tracks.forEach(track => track.stop())
      }
      state.isClosed = true
      await within(500, state.context?.close())
    }

    // The microphone closed by itself: a call, a headset that went away, or nobody listening.
    async function end(state) {
      if (state.over) return
      await closeMicrophone()
      native.postMessage({ run: state.run, ended: true })
    }

    function beat() { lastBeat = performance.now() }

    // Nobody who listens is silent for a second. Whatever happened to them, the microphone closes.
    function checkBeat(state) {
      if (performance.now() - lastBeat > 1000) end(state)
    }
    """
}
