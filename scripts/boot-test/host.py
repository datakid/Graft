import argparse
import base64
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import time

GIB = 1024 ** 3
SCRIPTS = pathlib.Path(__file__).resolve().parent
OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.ms.fd"
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.ms.fd"
DESTINATION_BYTES = 80 * GIB
SILENCE_SECONDS = 600


class Stuck(SystemExit):
    pass


def sh(*command):
    subprocess.run([str(part) for part in command], check=True)


def say(text):
    print(f"[{time.strftime('%H:%M:%S')}] {text}", flush=True)


def prepare(work, exe):
    sh("qemu-img", "create", "-q", "-f", "qcow2", work / "src.qcow2", "64G")
    sh("qemu-img", "create", "-q", "-f", "qcow2", work / "dst.qcow2", str(DESTINATION_BYTES))
    evidence = work / "evidence.img"
    sh("truncate", "-s", "2G", evidence)
    sh("parted", "-s", evidence, "mklabel", "msdos", "mkpart", "primary", "fat32", "1MiB", "100%")
    sh("mkfs.vfat", "-F", "32", "-n", "GRAFTEV", "--offset", "2048", evidence, str(2 * 1024 * 1024 - 1024))
    mode = work / "mode.txt"
    mode.write_text("migrate\n")
    sh("mcopy", "-i", f"{evidence}@@1M", mode, "::mode.txt")
    config = work / "config"
    config.mkdir()
    for item in SCRIPTS.iterdir():
        if item.suffix in (".ps1", ".cmd", ".xml"):
            shutil.copy(item, config / item.name)
    shutil.copy(exe, config / "graft.exe")
    sh("genisoimage", "-quiet", "-J", "-r", "-V", "CONFIG", "-o", work / "config.iso", config)


class Monitor:
    def __init__(self, path):
        self.socket = socket.socket(socket.AF_UNIX)
        for _ in range(100):
            try:
                self.socket.connect(str(path))
                break
            except OSError:
                time.sleep(0.2)
        self.socket.settimeout(1)
        self.drain()

    def drain(self):
        heard = b""
        try:
            while chunk := self.socket.recv(4096):
                heard += chunk
        except OSError:
            pass
        return heard.decode("utf-8", "replace")

    def ask(self, command):
        try:
            self.socket.sendall((command + "\n").encode())
        except OSError as failed:
            return str(failed)
        return "\n".join(line for line in self.drain().splitlines()[1:] if not line.startswith("(qemu)"))

    def send(self, command):
        try:
            self.socket.sendall((command + "\n").encode())
        except OSError:
            return
        self.drain()


def screenshot(monitor, out, name):
    ppm = out / f"{name}.ppm"
    monitor.send(f"screendump {ppm}")
    time.sleep(1)
    if ppm.exists():
        subprocess.run(["convert", str(ppm), str(out / f"{name}.png")], check=False)
        ppm.unlink()


def report_silence(monitor, out, name):
    say(f"::warning::phase {name} has gone quiet, reporting what the machine is doing")
    for sample in (1, 2):
        say(f"STALL sample {sample}\n{monitor.ask('info status')}\n{monitor.ask('info blockstats')}")
        if sample == 1:
            time.sleep(60)
    screenshot(monitor, out, f"{name}-quiet")
    picture = out / f"{name}-quiet.png"
    if picture.exists():
        small = out / f"{name}-quiet.jpg"
        subprocess.run(["convert", str(picture), "-resize", "640x", "-quality", "50", str(small)], check=False)
        if small.exists():
            say(f"STALL screen {base64.b64encode(small.read_bytes()).decode()}")


def drive(work, name, identifier, extra=""):
    return ["-drive", f"file={work / name},if=none,id={identifier},{extra}"]


def nvme(work, identifier, serial, boot=None):
    device = f"nvme,drive={identifier},serial={serial}"
    if boot is not None:
        device += f",bootindex={boot}"
    return drive(work, f"{identifier}.qcow2", identifier, "format=qcow2,cache=unsafe,discard=unmap") + ["-device", device]


def cd(path, identifier, port, boot=None):
    device = f"ide-cd,drive={identifier},bus=ide.{port}"
    if boot is not None:
        device += f",bootindex={boot}"
    return ["-drive", f"file={path},if=none,id={identifier},media=cdrom,readonly=on", "-device", device]


def evidence_disk(work):
    return drive(work, "evidence.img", "evidence", "format=raw,cache=writethrough") + ["-device", "ide-hd,drive=evidence,bus=ide.2,serial=GRAFTEVD"]


def phase(work, out, name, devices, minutes, press_key=False):
    say(f"phase {name} starts")
    state = work / f"tpm-{name}"
    state.mkdir()
    tpm_socket = state / "sock"
    tpm = subprocess.Popen(["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={state}", "--ctrl", f"type=unixio,path={tpm_socket}", "--terminate"])
    for _ in range(50):
        if tpm_socket.exists():
            break
        time.sleep(0.2)
    variables = work / f"vars-{name}.fd"
    shutil.copy(OVMF_VARS, variables)
    serial = out / f"serial-{name}.log"
    monitor_socket = work / f"mon-{name}.sock"
    command = [
        "qemu-system-x86_64",
        "-machine", "q35,accel=kvm,smm=on",
        "-cpu", "host",
        "-smp", "4",
        "-m", "8G",
        "-rtc", "base=localtime",
        "-global", "driver=cfi.pflash01,property=secure,value=on",
        "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={OVMF_CODE}",
        "-drive", f"if=pflash,format=raw,unit=1,file={variables}",
        "-chardev", f"socket,id=chrtpm,path={tpm_socket}",
        "-tpmdev", "emulator,id=tpm0,chardev=chrtpm",
        "-device", "tpm-crb,tpmdev=tpm0",
        "-vga", "std",
        "-display", "none",
        "-nic", "none",
        "-serial", f"file:{serial}",
        "-monitor", f"unix:{monitor_socket},server,nowait",
    ] + devices
    machine = subprocess.Popen(command)
    monitor = Monitor(monitor_socket)
    started = time.monotonic()
    if press_key:
        while time.monotonic() - started < 40 and machine.poll() is None:
            monitor.send("sendkey ret")
            time.sleep(1)
    seen = 0
    shots = 0
    next_shot = started + 60
    halting = None
    heard = started
    reported = False
    while machine.poll() is None:
        time.sleep(5)
        if serial.exists():
            data = serial.read_bytes()
            cut = data.rfind(b"\n") + 1
            for line in data[seen:cut].decode("utf-8", "replace").splitlines():
                if "GRAFT-" in line:
                    say(line[line.index("GRAFT-"):])
                    heard = time.monotonic()
                if "GRAFT-SHUTDOWN" in line:
                    halting = halting or time.monotonic()
            seen = max(seen, cut)
        if name == "migrate" and not reported and time.monotonic() - heard > SILENCE_SECONDS:
            reported = True
            report_silence(monitor, out, name)
        if halting and time.monotonic() - halting > 600:
            say(f"::warning::phase {name} did not power off ten minutes after asking, forcing it")
            screenshot(monitor, out, f"{name}-hung")
            monitor.send("quit")
            halting = time.monotonic()
        if time.monotonic() >= next_shot:
            shots += 1
            screenshot(monitor, out, f"{name}-{shots:03d}")
            next_shot += 120
        if time.monotonic() - started > minutes * 60:
            screenshot(monitor, out, f"{name}-timeout")
            machine.kill()
            machine.wait()
            tpm.kill()
            raise Stuck(f"::error::phase {name} did not finish in {minutes} minutes")
    tpm.kill()
    say(f"phase {name} ended after {int(time.monotonic() - started)} s, exit {machine.returncode}")
    return serial.read_bytes().decode("utf-8", "replace") if serial.exists() else ""


def install_windows(work, out, iso):
    for name in ("install", "install-again"):
        sh("qemu-img", "create", "-q", "-f", "qcow2", work / "src.qcow2", "64G")
        try:
            return phase(
                work, out, name,
                nvme(work, "src", "GRAFTSRC", boot=1)
                + cd(iso, "windows", 0, boot=0)
                + cd(work / "config.iso", "config", 1),
                45, press_key=True,
            )
        except Stuck:
            if name == "install-again":
                raise
            say("::warning::Windows setup hung before Graft ran, installing once more on an empty disk")


def require(condition, message):
    if not condition:
        raise SystemExit(f"::error::{message}")


def recovery_enabled(log, tag):
    return re.search(rf"GRAFT-{tag}\s+Windows RE status:\s+Enabled", log) is not None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--iso", required=True)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    arguments = parser.parse_args()
    work = pathlib.Path(arguments.work).resolve()
    out = pathlib.Path(arguments.out).resolve()
    work.mkdir(parents=True, exist_ok=True)
    out.mkdir(parents=True, exist_ok=True)
    prepare(work, arguments.exe)

    try:
        install = install_windows(work, out, pathlib.Path(arguments.iso).resolve())
        require("GRAFT-INSTALLED" in install, "Windows did not finish installing")

        migrate = phase(
            work, out, "migrate",
            nvme(work, "src", "GRAFTSRC", boot=1) + nvme(work, "dst", "GRAFTDST") + evidence_disk(work),
            60,
        )
        require("GRAFT-BUGCHECK" not in migrate, "Windows crashed during the migration phase")
        require("GRAFT-MIGRATED " in migrate, "the migration did not finish")
        require("GRAFT-PROBEALL ready=1 usable=1" in migrate, "probe did not offer the one usable disk")
        require("GRAFT-USEDDISK partitions=1 letters=0" in migrate, "the destination did not start out as a used disk")
        require("GRAFT-BITLOCKER volume=NTFS disk=-FVE-FS- refused=1" in migrate, "an unlocked BitLocker volume was not refused")
        require(recovery_enabled(migrate, "SOURCEWINRE"), "the source has no recovery environment to copy")
        require("GRAFT-MIGRATED run=2 " not in migrate, "Graft refused to run, so there is no copy to boot")
        passed = (
            "GRAFT-MIGRATED run=0 verify=3" in migrate
            and "verify: partly checked" in migrate
            and "verify FAILED" not in migrate
        )

        boot = phase(work, out, "boot", nvme(work, "dst", "GRAFTDST", boot=1), 40)
        require("GRAFT-DONE-BOOT" in boot, "the copy did not boot to a working Windows")
        require(f"GRAFT-BOOT size={DESTINATION_BYTES} " in boot, "Windows did not run from the destination")
        require("GRAFT-PAYLOAD good=24 bad=0" in boot, "files differ on the booted copy")
        require("GRAFT-AUTOMOUNT off=0" in boot, "the booted copy has automatic mounting switched off")
        require(recovery_enabled(boot, "WINRE"), "the booted copy has its recovery environment off")
        require("GRAFT-LAYOUT partitions=7 same=1" in boot, "the copy's partitions differ from the source's")
        require("GRAFT-DATA good=8 bad=0" in boot, "files on the data volume differ on the booted copy")
        require("GRAFT-VENDOR good=2 bad=0" in boot, "a manufacturer partition differs on the booted copy")
        require("GRAFT-DATALETTER R" in boot, "the data volume changed its drive letter on the booted copy")
        say("::notice::the copy booted alone and its files match")
        require(passed, "the copy booted, the migration did not report PASS")
    finally:
        files = out / "evidence"
        files.mkdir(exist_ok=True)
        subprocess.run(["mcopy", "-s", "-n", "-i", f"{work / 'evidence.img'}@@1M", "::", str(files)], check=False)


if __name__ == "__main__":
    sys.exit(main())
