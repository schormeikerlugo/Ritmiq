"""Measure synthetic playback through an SSH forward and disposable Cortex container."""
import io
from pathlib import Path
import secrets
import socket
import statistics
import subprocess
import tarfile
import threading
import time
import wave

import gi

gi.require_version("Gst", "1.0")
from gi.repository import Gst

ROOT = Path(__file__).resolve().parents[3]
SSH = ["ssh", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oForwardAgent=no",
       "-oUpdateHostKeys=no", "-oExitOnForwardFailure=yes", "-oConnectTimeout=5"]
HOST = "cortex"
Gst.init(None)
private = Path.home() / ".local/share/ritmiq-native/gstreamer-1.0" / ".".join(map(str, Gst.version()[:3]))
if private.is_dir():
    Gst.Registry.get().scan_path(str(private))
if not Gst.ElementFactory.find("souphttpsrc"):
    raise SystemExit("Falta souphttpsrc")

def measure(uri):
    pipeline = Gst.ElementFactory.make("playbin3")
    sink = Gst.ElementFactory.make("fakesink")
    sink.set_property("sync", True)
    pipeline.set_property("audio-sink", sink)
    pipeline.set_property("flags", 2 | 16)
    pipeline.set_property("uri", uri)
    ready = threading.Event()
    def first(_pad, _info):
        ready.set()
        return Gst.PadProbeReturn.REMOVE
    sink.get_static_pad("sink").add_probe(Gst.PadProbeType.BUFFER, first)
    try:
        start = time.perf_counter()
        pipeline.set_state(Gst.State.PLAYING)
        if not ready.wait(5):
            raise RuntimeError("Sin PCM en 5 s")
        return (time.perf_counter() - start) * 1000
    finally:
        pipeline.set_state(Gst.State.NULL)

def main():
    data = io.BytesIO()
    with wave.open(data, "wb") as w:
        w.setparams((1,2,48000,0,"NONE",""))
        w.writeframes(bytes(960000))
    payload = io.BytesIO()
    with tarfile.open(fileobj=payload,mode="w:gz") as archive:
        archive.add(ROOT/"packages/server-core/src",arcname="packages/server-core/src")
        archive.add(ROOT/"packages/server-core/package.json",arcname="packages/server-core/package.json")
        info=tarfile.TarInfo("test.wav")
        info.size=len(data.getvalue())
        archive.addfile(info,io.BytesIO(data.getvalue()))
        js=b"""
import http from 'node:http';
import {serveLocalFile} from './packages/server-core/src/lan-server.js';
const server=http.createServer((req,res)=>serveLocalFile(req,res,'/app/test.wav'));
server.listen(3941,'0.0.0.0',()=>console.log('READY'));
setTimeout(()=>process.exit(0),60000);
"""
        info=tarfile.TarInfo("probe.mjs")
        info.size=len(js)
        archive.addfile(info,io.BytesIO(js))
    image=subprocess.check_output([*SSH,HOST,'docker inspect --format "{{.Image}}" ritmiq-server'],text=True).strip()
    if not image.startswith("sha256:") or len(image)!=71 or not all(c in '0123456789abcdef' for c in image[7:]):
        raise RuntimeError("Imagen no válida")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        local=sock.getsockname()[1]
    port=40000+secrets.randbelow(15000)
    name="ritmiq-probe-"+secrets.token_hex(6)
    cmd=f"docker run --name {name} -i --rm --cpus=1 --memory=256m -p 127.0.0.1:{port}:3941 --entrypoint sh -w /app {image} -ec 'tar xzf - && node probe.mjs'"
    with subprocess.Popen([*SSH,"-L",f"127.0.0.1:{local}:127.0.0.1:{port}",HOST,cmd],
                          stdin=subprocess.PIPE,stdout=subprocess.PIPE) as proc:
        try:
            proc.stdin.write(payload.getvalue())
            proc.stdin.close()
            if proc.stdout.readline().strip()!=b"READY":
                raise RuntimeError("Falló el arranque en Cortex")
            timings=[measure(f"http://127.0.0.1:{local}/test.wav") for _ in range(20)]
            print("Cortex → SSH → GStreamer, 20 inicios, ms:",
                  "primero",round(timings[0],2),"mediana",round(statistics.median(timings),2),
                  "p95",round(sorted(timings)[18],2))
        finally:
            subprocess.run([*SSH,HOST,"docker","rm","-f",name],stdout=subprocess.DEVNULL,timeout=12)

if __name__=="__main__":
    main()
