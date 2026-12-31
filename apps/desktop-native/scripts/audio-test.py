"""Exercise GStreamer against a private PipeWire graph with one null sink."""
from contextlib import ExitStack
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]


def graph(env):
    p = subprocess.run(["pw-dump"], env=env, capture_output=True, timeout=4)
    if p.returncode:
        return []
    return json.loads(p.stdout)


def nodes(env, kind):
    return [n["info"]["props"] for n in graph(env)
            if n["type"] == "PipeWire:Interface:Node"
            and n["info"]["props"].get("media.class") == kind]


def server(env, stack):
    root = Path(env["PIPEWIRE_RUNTIME_DIR"])
    conf = root / "pipewire/pipewire.conf.d"
    conf.mkdir(parents=True)
    (conf / "test.conf").write_text("""
context.properties = { core.name = ritmiq-test }
context.objects = [
  { factory = adapter args = {
    factory.name = support.null-audio-sink
    node.name = ritmiq-null
    node.description = "Ritmiq test"
    media.class = Audio/Sink
    audio.position = [ FL FR ]
  } }
]
""")
    def launch(cmd):
        p = stack.enter_context(subprocess.Popen(cmd, env=env))
        stack.callback(p.terminate)
        return p
    pw = launch(["pipewire"])
    deadline = time.monotonic() + 10
    while not (root / "ritmiq-test").exists():
        if pw.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("No arrancó el servidor privado")
        time.sleep(0.05)
    # policy does not enable the ALSA, Bluetooth or video hardware monitors.
    wp = launch(["wireplumber", "--profile=policy"])
    while not any(n.get("type") == "PipeWire:Interface:Port" for n in graph(env)):
        if wp.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("PipeWire no ha configurado los puertos de prueba")
        time.sleep(0.05)
    assert [n["node.name"] for n in nodes(env, "Audio/Sink")] == ["ritmiq-null"]


def tone(file, codec, seconds=4, extra=()):
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                    f"sine=frequency=1000:sample_rate=48000:duration={seconds}",
                    "-metadata", f"title=Señal de prueba · {file.suffix[1:].upper()}",
                    "-metadata", "artist=Ritmiq", "-metadata", "album=Calibración",
                    "-c:a", codec, *extra, file], check=True)


def sample(pid, seconds):
    stat = Path(f"/proc/{pid}/stat")
    def ticks():
        fields = stat.read_text().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])
    start = time.monotonic()
    before = ticks()
    time.sleep(seconds)
    delta = ticks() - before
    elapsed = time.monotonic() - start
    rollup = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    pss = int(next(l.split()[1] for l in rollup if l.startswith("Pss:")))
    return dict(seconds=round(elapsed, 2), pss_mib=round(pss/1024, 2),
                cpu_percent_one_core=round(100*delta/os.sysconf("SC_CLK_TCK")/elapsed, 2))


def mpris(env):
    def control(*args):
        return subprocess.check_output(["playerctl", "-p", "ritmiq_native", *args],
                                       text=True, env=env, timeout=4).strip()
    assert control("status") == "Playing"
    assert control("metadata", "artist") == "Ritmiq"
    control("pause")
    assert control("status") == "Paused"
    control("volume", "0.38")
    assert abs(float(control("volume"))-0.38) < 0.001
    control("position", "1.5")
    assert abs(float(control("position"))-1.5) < 0.1
    control("shuffle", "On")
    assert control("shuffle") == "On"
    control("loop", "Track")
    assert control("loop") == "Track"
    control("play")
    assert control("status") == "Playing"
    control("stop")
    assert control("status") == "Stopped"
    print("MPRIS: estado, metadatos, pausa, volumen, posición, aleatorio, repetición y parada OK")


def measure(env, root, seconds, settle):
    long = root / "calibración.flac"
    tone(long, "flac", seconds+settle+15)
    metrics = {}
    # The integration run left an enabled custom EQ in this private profile.
    settings = root / "ritmiq-native/audio.ini"
    assert settings.is_file()
    original = settings.read_bytes()
    settings.unlink()
    for mode, files in [("idle", []), ("flac", [long]), ("flac_eq", [long])]:
        if mode == "flac_eq":
            settings.write_bytes(original)
        with subprocess.Popen([ROOT / "target/release/ritmiq-native", *files], env=env) as app:
            try:
                time.sleep(settle)
                assert app.poll() is None
                assert bool(nodes(env, "Stream/Output/Audio")) == bool(files)
                metrics[mode] = sample(app.pid, seconds)
                metrics[mode]["settle_seconds"] = settle
                assert bool(nodes(env, "Stream/Output/Audio")) == bool(files)
                if mode == "flac":
                    mpris(env)
            finally:
                app.terminate()
    return metrics


def run(output, seconds, settle=3):
    output.mkdir(parents=True, exist_ok=True)
    # The outer headless.py supplies a fresh HOME, a private Broadway socket
    # and a memory-only preferences backend.
    with tempfile.TemporaryDirectory(prefix="ritmiq-pw-") as tmp, ExitStack() as stack:
        root = Path(tmp)
        env = dict(os.environ, XDG_CONFIG_HOME=tmp, PIPEWIRE_RUNTIME_DIR=tmp,
                   PIPEWIRE_REMOTE="ritmiq-test", XDG_STATE_HOME=tmp)
        server(env, stack)
        formats = [("wav","pcm_s16le"), ("flac","flac"), ("ogg","libvorbis"),
                   ("opus","libopus"), ("mp3","libmp3lame"), ("m4a","aac"),
                   ("webm","libopus")]
        files = []
        for ext, codec in formats:
            file = root / f"señal local.{ext}"
            tone(file, codec)
            files.append(file)
        files[0].with_suffix(".lrc").write_text(
            "[00:00.00]Inicio de calibración\n[00:01.00]Segundo uno\n[00:02.00]Segundo dos\n")
        dash = root / "fragmentado.m4a"
        tone(dash, "aac", extra=("-movflags", "frag_keyframe+empty_moov+default_base_moof",
                                "-frag_duration", "500000"))
        files.append(dash)
        invalid = root / "incorrecto.mp3"
        invalid.write_bytes(b"not audio")
        subprocess.run([ROOT / "target/debug/examples/audio", output, invalid, *files],
                       env=dict(env, G_DEBUG="fatal-warnings"), check=True, timeout=100)
        if seconds:
            data = measure(env, root, seconds, settle)
            print(data)
            (output / "resources.json").write_text(json.dumps(data, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--measure", type=int, default=0, metavar="SECONDS")
    parser.add_argument("--settle", type=int, default=3, choices=range(3, 21), metavar="SECONDS")
    args = parser.parse_args()
    if not 0 <= args.measure <= 40:
        sys.exit("El intervalo de medición debe estar entre 0 y 40 segundos")
    if os.environ.get("GDK_BACKEND") != "broadway" and os.environ.get("WLR_BACKENDS") != "headless":
        sys.exit("Ejecutar con scripts/headless.py en una sesión D-Bus aislada")
    run(args.output.resolve(), args.measure, args.settle)
