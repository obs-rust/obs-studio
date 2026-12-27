#!/usr/bin/env -S uv run --script
"""obs-websocket v5 Tier 4 black-box suite.

Language-independent wire-level tests: launches a real OBS process (headless,
xvfb or the platform's existing headless option) with obs-websocket enabled and
asserts on the documented v5 protocol only - Hello/Identify auth handshake
(with and without password), every request type listed in
plugins/obs-websocket/docs, event subscription delivery, batch requests and
error codes. No implementation hooks; the same suite runs unchanged against the
C++ server and the Rust port.

See README.md for the run command.
"""

import argparse
import asyncio
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

import websockets

from obsws import (
    ObsWsClient,
    SUB_ALL,
    SUB_CONFIG,
    SUB_GENERAL,
    SUB_INPUTS,
    SUB_NONE,
    SUB_SCENES,
    SUB_VENDORS,
    STATUS_SUCCESS,
    STATUS_MISSING_REQUEST_TYPE,
    STATUS_UNKNOWN_REQUEST_TYPE,
    STATUS_UNSUPPORTED_BATCH_EXECUTION_TYPE,
    STATUS_MISSING_REQUEST_FIELD,
    STATUS_MISSING_REQUEST_DATA,
    STATUS_INVALID_REQUEST_FIELD,
    STATUS_INVALID_REQUEST_FIELD_TYPE,
    STATUS_REQUEST_FIELD_OUT_OF_RANGE,
    STATUS_REQUEST_FIELD_EMPTY,
    STATUS_TOO_MANY_REQUEST_FIELDS,
    STATUS_OUTPUT_RUNNING,
    STATUS_OUTPUT_NOT_RUNNING,
    STATUS_OUTPUT_PAUSED,
    STATUS_OUTPUT_NOT_PAUSED,
    STATUS_STUDIO_MODE_NOT_ACTIVE,
    STATUS_RESOURCE_NOT_FOUND,
    STATUS_RESOURCE_ALREADY_EXISTS,
    STATUS_INVALID_RESOURCE_TYPE,
    STATUS_INVALID_RESOURCE_STATE,
    STATUS_INVALID_INPUT_KIND,
    STATUS_RESOURCE_NOT_CONFIGURABLE,
    STATUS_INVALID_FILTER_KIND,
    STATUS_RESOURCE_CREATION_FAILED,
    STATUS_RESOURCE_ACTION_FAILED,
    STATUS_REQUEST_PROCESSING_FAILED,
    STATUS_CANNOT_ACT,
    CLOSE_MESSAGE_DECODE_ERROR,
    CLOSE_MISSING_DATA_FIELD,
    CLOSE_INVALID_DATA_FIELD_TYPE,
    CLOSE_INVALID_DATA_FIELD_VALUE,
    CLOSE_UNKNOWN_OP_CODE,
    CLOSE_NOT_IDENTIFIED,
    CLOSE_ALREADY_IDENTIFIED,
    CLOSE_AUTHENTICATION_FAILED,
    CLOSE_UNSUPPORTED_RPC_VERSION,
)

PORT = int(os.environ.get("TIER4_PORT", "4455"))
URI = f"ws://127.0.0.1:{PORT}"
PASSWORD = "tier4-test-password"

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append((name, bool(ok), detail))
    status = "PASS" if ok else "FAIL"
    line = f"{status} {name}"
    if detail and not ok:
        line += f"  -- {detail}"
    print(line, flush=True)


def wait_for_port(port, timeout=60.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), 0.25):
                return True
        except OSError:
            time.sleep(0.25)
    return False


def wait_for_port_closed(port, timeout=30.0):
    """Wait until the previous OBS has let go of the port."""
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            socket.create_connection(("127.0.0.1", port), 0.25).close()
            time.sleep(0.5)
        except OSError:
            return True
    return False


class ObsServer:
    """Launches obs headless under xvfb with an isolated profile/config."""

    def __init__(self, obs_bin, port, password=None, keep_home=None,
                 profile=None, extra_env=None, confirm_on_exit=False):
        self.obs_bin = obs_bin
        self.confirm_on_exit = confirm_on_exit
        self.extra_env = extra_env or {}
        self.port = port
        self.password = password
        self.profile = profile
        self.home = keep_home or tempfile.mkdtemp(prefix="obs-tier4-")
        self.proc = None

    def _write_profile(self):
        """Start OBS on a profile named Tier4 with the given basic.ini
        sections ({section: {key: value}}) instead of a first-run one."""
        cfg = os.path.join(self.home, ".config", "obs-studio")
        prof = os.path.join(cfg, "basic", "profiles", "Tier4")
        os.makedirs(prof, exist_ok=True)
        os.makedirs(os.path.join(cfg, "basic", "scenes"), exist_ok=True)
        with open(os.path.join(cfg, "global.ini"), "w") as f:
            f.write("[General]\nFirstRun=true\n")
        with open(os.path.join(cfg, "user.ini"), "w") as f:
            f.write("[General]\nFirstRun=true\n"
                    + ("" if self.confirm_on_exit else "ConfirmOnExit=false\n")
                    + "WarnBeforeStoppingRecord=false\n"
                    "[Basic]\nProfile=Tier4\nProfileDir=Tier4\n"
                    "SceneCollection=Tier4\nSceneCollectionFile=Tier4\n")
        ini = {"General": {"Name": "Tier4"}}
        for section, values in self.profile.items():
            ini.setdefault(section, {}).update(values)
        with open(os.path.join(prof, "basic.ini"), "w") as f:
            for section, values in ini.items():
                f.write(f"[{section}]\n")
                for key, value in values.items():
                    f.write(f"{key}={value}\n")
                f.write("\n")

    def _write_config(self):
        cfg_dir = os.path.join(
            self.home, ".config", "obs-studio", "plugin_config", "obs-websocket")
        os.makedirs(cfg_dir, exist_ok=True)
        cfg = {
            "first_load": False,
            "server_enabled": True,
            "server_port": self.port,
            "alerts_enabled": False,
            "auth_required": self.password is not None,
            "debug_enabled": True,
        }
        if self.password is not None:
            cfg["server_password"] = self.password
        with open(os.path.join(cfg_dir, "config.json"), "w") as f:
            json.dump(cfg, f)

    def start(self):
        self._write_config()
        if self.profile is not None:
            self._write_profile()
        env = dict(os.environ)
        env["HOME"] = self.home
        # Stay headless: never attach to the developer's Wayland session
        # (Qt prefers it over the X display xvfb-run provides).
        env.pop("WAYLAND_DISPLAY", None)
        env["QT_QPA_PLATFORM"] = "xcb"
        env.update(self.extra_env)
        for var in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
            env.pop(var, None)
        xvfb = shutil.which("xvfb-run")
        if xvfb is not None:
            cmd = [xvfb, "-a", self.obs_bin]
        else:
            cmd = [self.obs_bin]
        # --multi: another OBS on the same machine (a developer's, or a
        # parallel run) must not make this one wait at the single-instance
        # dialog.
        cmd += ["--multi", "--disable-shutdown-check", "--disable-updater",
                "--disable-missing-files-check"]
        # An OBS from an earlier phase or CI step can still hold the port
        # while it shuts down: this one's server would fail to listen and
        # the tests would talk to the old one until it exits.
        if not wait_for_port_closed(self.port, timeout=60):
            raise RuntimeError(
                f"port {self.port} is still in use before starting OBS")
        self.log = os.path.join(self.home, "obs.log")
        self.logf = open(self.log, "w")
        self.proc = subprocess.Popen(
            cmd, env=env, stdout=self.logf, stderr=subprocess.STDOUT,
            preexec_fn=os.setsid)
        if not self._wait_for_server(timeout=90):
            self.dump_log(60)
            raise RuntimeError(
                f"obs-websocket did not start on port {self.port} (log above)")

    def _wait_for_server(self, timeout):
        """Wait for this OBS's own server, by its log: an open port alone
        could be another process's."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            try:
                with open(self.log) as f:
                    log = f.read()
            except OSError:
                log = ""
            if "[WebSocketServer::Start] Listen failed" in log:
                return False
            if "[WebSocketServer::Start] Server started successfully" in log:
                return wait_for_port(self.port, timeout=max(1.0, deadline - time.time()))
            if self.proc.poll() is not None:
                return False
            time.sleep(0.25)
        return False

    def dump_log(self, lines=40):
        try:
            with open(self.log) as f:
                tail = f.readlines()[-lines:]
            sys.stdout.write("--- obs log tail ---\n" + "".join(tail) +
                             "--- end obs log ---\n")
        except OSError:
            pass

    def report_failure(self):
        """A test failed: say whether OBS is still running (a refused
        connection mid-suite usually means it died) and show its log."""
        if self.proc is None:
            return
        code = self.proc.poll()
        if code is None:
            print("--- obs is still running ---", flush=True)
        elif code < 0:
            print(f"--- obs died from signal {-code} ({signal.Signals(-code).name}) ---", flush=True)
        else:
            print(f"--- obs exited with code {code} ---", flush=True)
        self.dump_log(200)

    def stop(self):
        if self.proc is not None:
            pgid = os.getpgid(self.proc.pid)
            try:
                os.killpg(pgid, signal.SIGTERM)
                self.proc.wait(timeout=15)
            except Exception:
                try:
                    os.killpg(pgid, signal.SIGKILL)
                except Exception:
                    pass
            # xvfb-run can exit before the OBS under it: the next phase, or
            # the next CI step, must find the port free.
            if not wait_for_port_closed(self.port, timeout=30):
                try:
                    os.killpg(pgid, signal.SIGKILL)
                except Exception:
                    pass
                wait_for_port_closed(self.port, timeout=15)
        try:
            self.logf.close()
        except Exception:
            pass


# ---------------------------------------------------------------------------
# Protocol-envelope helpers
# ---------------------------------------------------------------------------

def resp_status(resp):
    return resp.get("d", {}).get("requestStatus", {})


def check_response(name, resp, request_type, expected_codes):
    """Assert the RequestResponse envelope is well formed and code is expected."""
    status = resp_status(resp)
    ok = (
        resp.get("op") == 7
        and resp.get("d", {}).get("requestType") == request_type
        and status.get("result") is not None
        and isinstance(status.get("result"), bool)
        and status.get("code") in expected_codes
    )
    if os.environ.get("TIER4_VERBOSE"):
        print(f"  code={status.get('code')} type={request_type}", flush=True)
    check(name, ok,
          f"op={resp.get('op')} status={status} expected={expected_codes}")
    return status


async def new_identified_client(subscriptions=SUB_ALL, rpc_version=1):
    """Connect and Identify on the no-auth server."""
    c = ObsWsClient(URI)
    hello = await c.connect()
    assert hello.get("op") == 0, f"expected Hello op=0, got {hello}"
    await c.identify(rpc_version=rpc_version,
                     event_subscriptions=subscriptions)
    msg = await c.wait_op(2)
    assert msg.get("op") == 2, f"expected Identified op=2, got {msg}"
    return c, hello


# ---------------------------------------------------------------------------
# Handshake tests
# ---------------------------------------------------------------------------

async def test_handshake_no_password():
    c = ObsWsClient(URI)
    hello = await c.connect()
    ok = (hello.get("op") == 0
          and "obsWebSocketVersion" in hello.get("d", {})
          and "rpcVersion" in hello.get("d", {})
          and "authentication" not in hello.get("d", {}))
    check("handshake:no-auth hello", ok, json.dumps(hello)[:200])
    await c.identify(event_subscriptions=SUB_ALL)
    ident = await c.wait_op(2)
    ok = (ident.get("op") == 2
          and ident.get("d", {}).get("negotiatedRpcVersion") == 1)
    check("handshake:no-auth identified", ok, json.dumps(ident)[:200])
    await c.close_conn()


async def test_request_before_identify():
    c = ObsWsClient(URI)
    await c.connect()
    await c.ws.send(json.dumps(
        {"op": 6, "d": {"requestType": "GetVersion", "requestId": "x"}}))
    await asyncio.sleep(2)
    await c.close_conn()
    check("handshake:request-before-identify closes 4007",
          c.close.code == CLOSE_NOT_IDENTIFIED,
          f"close={c.close}")


async def test_double_identify():
    c, _ = await new_identified_client()
    await c.identify()
    await asyncio.sleep(2)
    await c.close_conn()
    check("handshake:double-identify closes 4008",
          c.close.code == CLOSE_ALREADY_IDENTIFIED,
          f"close={c.close}")


async def test_bad_rpc_version():
    c = ObsWsClient(URI)
    await c.connect()
    await c.identify(rpc_version=0)
    await asyncio.sleep(2)
    await c.close_conn()
    check("handshake:bad rpcVersion closes 4010",
          c.close.code == CLOSE_UNSUPPORTED_RPC_VERSION,
          f"close={c.close}")


async def test_unknown_opcode():
    c, _ = await new_identified_client()
    await c.send_raw({"op": 999, "d": {}})
    await asyncio.sleep(2)
    await c.close_conn()
    check("proto:unknown-opcode closes 4006",
          c.close.code == CLOSE_UNKNOWN_OP_CODE, f"close={c.close}")


async def test_malformed_json():
    c, _ = await new_identified_client()
    await c.send_raw("{{{{not json")
    await asyncio.sleep(2)
    await c.close_conn()
    check("proto:malformed-json closes 4002",
          c.close.code == CLOSE_MESSAGE_DECODE_ERROR,
          f"close={c.close}")


async def test_excessive_nesting():
    # Both parsers used to recurse on untrusted frames before Identify and
    # could exhaust the worker thread's stack instead of closing the client.
    for name, subprotocol, payload in (
        ("json", "obswebsocket.json",
         '{"op":1,"d":{"rpcVersion":1,"x":' +
         "[" * 500000 + "0" + "]" * 500000 + "}}"),
        ("msgpack", "obswebsocket.msgpack", b"\x91" * 50000 + b"\xc0"),
    ):
        code = None
        try:
            async with websockets.connect(
                    URI, subprotocols=[subprotocol], max_size=16 * 1024 * 1024) as ws:
                await ws.recv()  # Hello; the payload is deliberately pre-auth.
                await ws.send(payload)
                try:
                    await asyncio.wait_for(ws.recv(), timeout=10)
                except websockets.exceptions.ConnectionClosed as exc:
                    code = exc.code
        except (OSError, asyncio.TimeoutError, websockets.exceptions.WebSocketException):
            pass
        check(f"proto:{name}-depth closes 4002",
              code == CLOSE_MESSAGE_DECODE_ERROR, f"close={code}")
        check(f"proto:{name}-depth keeps server alive",
              wait_for_port(PORT, timeout=2))


async def test_identify_missing_rpc_version():
    c = ObsWsClient(URI)
    await c.connect()
    await c.identify(raw_d={})
    await asyncio.sleep(2)
    await c.close_conn()
    check("handshake:missing rpcVersion closes "
          f"{CLOSE_MISSING_DATA_FIELD}/{CLOSE_UNSUPPORTED_RPC_VERSION}",
          c.close.code in (CLOSE_MISSING_DATA_FIELD,
                           CLOSE_UNSUPPORTED_RPC_VERSION),
          f"close={c.close}")


# ---------------------------------------------------------------------------
# Request error-path tests
# ---------------------------------------------------------------------------

async def test_request_errors():
    c, _ = await new_identified_client()

    resp = await c.request("NoSuchRequestType")
    check_response("err:unknown-request-type", resp, "NoSuchRequestType",
                   [STATUS_UNKNOWN_REQUEST_TYPE])

    # Missing requestType at the message level closes the session (4003).
    c2, _ = await new_identified_client()
    await c2.ws.send(json.dumps({"op": 6, "d": {"requestId": "no-type"}}))
    await asyncio.sleep(2)
    await c2.close_conn()
    check("err:missing-request-type closes 4003",
          c2.close.code == CLOSE_MISSING_DATA_FIELD,
          f"close={c2.close}")

    resp = await c.request("Sleep", {"sleepMillis": 1})
    check_response("err:sleep-outside-batch", resp, "Sleep",
                   [STATUS_UNSUPPORTED_BATCH_EXECUTION_TYPE])

    resp = await c.request("CreateScene", {})
    check_response("err:missing-request-field", resp, "CreateScene",
                   [STATUS_MISSING_REQUEST_FIELD,
                    STATUS_MISSING_REQUEST_DATA])

    resp = await c.request("CreateScene", {"sceneName": 12345})
    check_response("err:invalid-field-type", resp, "CreateScene",
                   [STATUS_INVALID_REQUEST_FIELD_TYPE,
                    STATUS_INVALID_REQUEST_FIELD])

    resp = await c.request("GetInputList", {"inputKind": 7})
    check_response("err:optional-field-wrong-type", resp, "GetInputList",
                   [STATUS_INVALID_REQUEST_FIELD_TYPE,
                    STATUS_INVALID_REQUEST_FIELD,
                    STATUS_SUCCESS])

    resp = await c.request("SetInputVolume",
                           {"inputName": "no-such-input-xyz",
                            "inputVolumeMul": 0.5})
    check_response("err:resource-not-found", resp, "SetInputVolume",
                   [STATUS_RESOURCE_NOT_FOUND])

    await c.close_conn()


# ---------------------------------------------------------------------------
# Event delivery tests
# ---------------------------------------------------------------------------

async def test_event_delivery():
    c, _ = await new_identified_client(
        subscriptions=SUB_GENERAL | SUB_SCENES | SUB_CONFIG)
    scene = "T4EventScene"
    await c.request("CreateScene", {"sceneName": scene})
    ev = await c.wait_for_event("SceneCreated", timeout=8)
    ok = (ev is not None
          and ev.get("d", {}).get("eventData", {}).get("sceneName") == scene
          and ev.get("d", {}).get("eventIntent") is not None)
    check("event:SceneCreated delivered", ok, json.dumps(ev)[:300])

    await c.request("BroadcastCustomEvent",
                    {"eventData": {"tier4": "mark"}})
    ev = await c.wait_for_event("CustomEvent", timeout=8)
    ok = (ev is not None
          and ev.get("d", {}).get("eventData", {}).get("tier4") == "mark")
    check("event:CustomEvent delivered", ok, json.dumps(ev)[:300])

    c2, _ = await new_identified_client(subscriptions=SUB_NONE)
    await c.request("BroadcastCustomEvent",
                    {"eventData": {"tier4": "nope"}})
    await asyncio.sleep(1.5)
    check("event:none-subscription gets no events",
          c2.events("CustomEvent") == [])
    await c2.close_conn()
    await c.close_conn()


# ---------------------------------------------------------------------------
# Batch request tests
# ---------------------------------------------------------------------------

async def test_batch():
    c, _ = await new_identified_client()

    resp = await c.request_batch(
        [{"requestType": "GetVersion", "requestId": "b1"},
         {"requestType": "GetStats", "requestId": "b2"},
         {"requestType": "GetSceneList", "requestId": "b3"}],
        execution_type=0)
    d = resp.get("d", {})
    results = d.get("results", [])
    ok = (resp.get("op") == 9
          and len(results) == 3
          and [r.get("requestId") for r in results] == ["b1", "b2", "b3"]
          and all(r.get("requestStatus", {}).get("result") for r in results))
    check("batch:serial-ok", ok, json.dumps(resp)[:400])

    resp = await c.request_batch(
        [{"requestType": "GetVersion", "requestId": "hb1"},
         {"requestType": "NoSuchType", "requestId": "hb2"},
         {"requestType": "GetStats", "requestId": "hb3"}],
        execution_type=0, halt_on_failure=True)
    results = resp.get("d", {}).get("results", [])
    ok = (resp.get("op") == 9
          and len(results) == 2
          and results[0].get("requestStatus", {}).get("result") is True
          and results[1].get("requestStatus", {}).get("result") is False)
    check("batch:halt-on-failure", ok, json.dumps(resp)[:400])

    resp = await c.request_batch(
        [{"requestType": "GetVersion", "requestId": "nb1"},
         {"requestType": "NoSuchType", "requestId": "nb2"},
         {"requestType": "GetStats", "requestId": "nb3"}],
        execution_type=0, halt_on_failure=False)
    results = resp.get("d", {}).get("results", [])
    ok = (resp.get("op") == 9
          and len(results) == 3
          and results[1].get("requestStatus", {}).get("code")
          == STATUS_UNKNOWN_REQUEST_TYPE)
    check("batch:no-halt-continues", ok, json.dumps(resp)[:400])

    resp = await c.request_batch(
        [{"requestType": "GetVersion", "requestId": "pb1"}],
        execution_type=2)
    ok = (resp.get("op") == 9
          or resp_status(resp).get("code")
          == STATUS_UNSUPPORTED_BATCH_EXECUTION_TYPE)
    check("batch:parallel-accepted-or-206", ok, json.dumps(resp)[:300])

    await c.close_conn()


# ---------------------------------------------------------------------------
# Full request-type coverage
# ---------------------------------------------------------------------------

# Each entry: requestType, requestData, expected RequestStatus codes.
# `live` entries are filled at runtime with seeded resource values.
S = STATUS_SUCCESS


def coverage_matrix(ctx):
    """Build the per-request coverage table.

    ctx carries seeded values: scene, scene_b, color, media, filter_name,
    transition_name, transition_kind, scene_item_id, stream_rtmp_settings,
    output_name, hotkey_name, group_scene.
    """
    scene = ctx["scene"]
    scene_b = ctx["scene_b"]
    color = ctx["color"]
    media = ctx["media"]
    filt = ctx["filter_name"]
    trans = ctx["transition_name"]
    item = ctx["scene_item_id"]
    out = ctx["output_name"]
    hotkey = ctx["hotkey_name"]

    ok_or_missing = [S, STATUS_RESOURCE_NOT_FOUND]
    statey = [S, STATUS_OUTPUT_RUNNING, STATUS_OUTPUT_NOT_RUNNING,
              STATUS_INVALID_RESOURCE_STATE, STATUS_RESOURCE_NOT_FOUND,
              STATUS_CANNOT_ACT, STATUS_RESOURCE_NOT_CONFIGURABLE]
    act_fail = [S, STATUS_RESOURCE_ACTION_FAILED,
                STATUS_REQUEST_PROCESSING_FAILED,
                STATUS_OUTPUT_NOT_RUNNING, STATUS_INVALID_RESOURCE_STATE,
                STATUS_RESOURCE_NOT_FOUND, STATUS_CANNOT_ACT]

    return [
        # canvases
        ("GetCanvasList", {}, [S, STATUS_UNKNOWN_REQUEST_TYPE]),
        # config
        ("GetPersistentData", {"realm": "OBS_WEBSOCKET_DATA_REALM_GLOBAL",
                               "slotName": "tier4slot"}, ok_or_missing),
        ("SetPersistentData", {"realm": "OBS_WEBSOCKET_DATA_REALM_GLOBAL",
                               "slotName": "tier4slot", "slotValue": 42}, [S]),
        ("GetSceneCollectionList", {}, [S]),
        ("SetCurrentSceneCollection",
         {"sceneCollectionName": ctx["scene_collection"]}, [S]),
        ("GetProfileList", {}, [S]),
        ("SetCurrentProfile", {"profileName": ctx["profile"]}, [S]),
        ("GetProfileParameter", {"parameterCategory": "General",
                                 "parameterName": "Name"}, ok_or_missing),
        ("SetProfileParameter", {"parameterCategory": "Tier4",
                                 "parameterName": "K",
                                 "parameterValue": "v"}, [S]),
        ("GetVideoSettings", {}, [S]),
        ("SetVideoSettings",
         {"fpsNumerator": 30, "fpsDenominator": 1,
          "baseWidth": 1280, "baseHeight": 720,
          "outputWidth": 1280, "outputHeight": 720}, [S]),
        ("GetStreamServiceSettings", {}, [S]),
        ("SetStreamServiceSettings",
         {"streamServiceType": "rtmp_custom",
          "streamServiceSettings": ctx["stream_rtmp_settings"]}, [S]),
        ("GetRecordDirectory", {}, [S]),
        ("SetRecordDirectory", {"recordDirectory": ctx["record_dir"]}, [S]),
        # filters
        ("GetSourceFilterKindList", {}, [S]),
        ("GetSourceFilterList", {"sourceName": color}, [S]),
        ("GetSourceFilterDefaultSettings", {"filterKind": "color_filter"},
         [S, STATUS_INVALID_FILTER_KIND]),
        ("CreateSourceFilter",
         {"sourceName": color, "filterName": filt,
          "filterKind": "color_filter",
          "filterSettings": {}}, [S, STATUS_RESOURCE_ALREADY_EXISTS,
                                  STATUS_INVALID_FILTER_KIND]),
        ("RemoveSourceFilter",
         {"sourceName": color, "filterName": "T4FilterRemove"}, ok_or_missing),
        ("SetSourceFilterName",
         {"sourceName": color, "filterName": filt,
          "newFilterName": "T4FilterRenamed"}, [S]),
        ("GetSourceFilter", {"sourceName": color,
                             "filterName": "T4FilterRenamed"}, [S]),
        ("SetSourceFilterIndex",
         {"sourceName": color, "filterName": "T4FilterRenamed",
          "filterIndex": 0}, [S]),
        ("SetSourceFilterSettings",
         {"sourceName": color, "filterName": "T4FilterRenamed",
          "filterSettings": {"opacity": 80}, "overlay": False}, [S]),
        ("SetSourceFilterEnabled",
         {"sourceName": color, "filterName": "T4FilterRenamed",
          "filterEnabled": False}, [S]),
        # general
        ("GetVersion", {}, [S]),
        ("GetStats", {}, [S]),
        ("BroadcastCustomEvent", {"eventData": {"k": "v"}}, [S]),
        ("CallVendorRequest",
         {"vendorName": "obs-websocket-test",
          "requestType": "TestRequest", "requestData": {"a": 1}},
         [S, STATUS_RESOURCE_NOT_FOUND, STATUS_UNKNOWN_REQUEST_TYPE]),
        ("GetHotkeyList", {}, [S]),
        ("TriggerHotkeyByName", {"hotkeyName": hotkey}, [S,
          STATUS_RESOURCE_NOT_FOUND]),
        ("TriggerHotkeyByKeySequence",
         {"keyId": "OBS_KEY_S", "keyModifiers": {"shift": True}},
         [S, STATUS_INVALID_REQUEST_FIELD]),
        # Sleep is only valid inside a request batch on this server version.
        ("Sleep", {"sleepMillis": 25},
         [S, STATUS_UNSUPPORTED_BATCH_EXECUTION_TYPE]),
        # inputs
        ("GetInputList", {}, [S]),
        ("GetInputList", {"inputKind": "color_source_v3"}, [S]),
        ("GetInputKindList", {}, [S]),
        ("GetInputKindList", {"unversioned": True}, [S]),
        ("GetSpecialInputs", {}, [S]),
        ("CreateInput",
         {"sceneName": scene, "inputName": "T4Color2",
          "inputKind": "color_source_v3",
          "inputSettings": {"color": 4294901760},
          "sceneItemEnabled": True}, [S, STATUS_RESOURCE_ALREADY_EXISTS]),
        ("RemoveInput", {"inputName": "T4TempInput"},
         [S, STATUS_RESOURCE_NOT_FOUND]),
        ("SetInputName", {"inputName": color,
                          "newInputName": "T4ColorRenamed"}, [S]),
        ("GetInputDefaultSettings", {"inputKind": "color_source_v3"}, [S]),
        ("GetInputSettings", {"inputName": "T4ColorRenamed"}, [S]),
        ("SetInputSettings",
         {"inputName": "T4ColorRenamed",
          "inputSettings": {"color": 4278190080}, "overlay": True}, [S]),
        ("GetInputMute", {"inputName": media}, [S]),
        ("SetInputMute", {"inputName": media,
                          "inputMuted": True}, [S]),
        ("ToggleInputMute", {"inputName": media}, [S]),
        ("GetInputVolume", {"inputName": media}, [S]),
        ("SetInputVolume", {"inputName": media,
                            "inputVolumeMul": 0.5}, [S]),
        ("GetInputAudioBalance", {"inputName": media}, [S]),
        ("SetInputAudioBalance", {"inputName": media,
                                  "inputAudioBalance": 0.5}, [S]),
        ("GetInputAudioSyncOffset", {"inputName": media}, [S]),
        ("SetInputAudioSyncOffset",
         {"inputName": media, "inputAudioSyncOffset": 0}, [S]),
        ("GetInputAudioMonitorType", {"inputName": media}, [S]),
        ("SetInputAudioMonitorType",
         {"inputName": media,
          "monitorType": "OBS_MONITORING_TYPE_NONE"}, [S]),
        ("GetInputAudioTracks", {"inputName": media}, [S]),
        ("SetInputAudioTracks",
         {"inputName": media,
          "inputAudioTracks": {"1": True}}, [S]),
        # Deinterlace requests need an async input (the media source);
        # a sync input such as a color source answers 604.
        ("GetInputDeinterlaceMode", {"inputName": media}, [S]),
        ("SetInputDeinterlaceMode",
         {"inputName": media,
          "inputDeinterlaceMode": "OBS_DEINTERLACE_MODE_DISABLE"}, [S]),
        ("GetInputDeinterlaceFieldOrder", {"inputName": media}, [S]),
        ("SetInputDeinterlaceFieldOrder",
         {"inputName": media,
          "inputDeinterlaceFieldOrder":
              "OBS_DEINTERLACE_FIELD_ORDER_TOP"}, [S]),
        ("GetInputDeinterlaceMode", {"inputName": "T4ColorRenamed"},
         [STATUS_INVALID_RESOURCE_STATE]),
        ("GetInputPropertiesListPropertyItems",
         {"inputName": media, "propertyName": ctx["media_list_property"]},
         [S, STATUS_INVALID_REQUEST_FIELD, STATUS_RESOURCE_NOT_FOUND,
          STATUS_INVALID_RESOURCE_TYPE]),
        ("PressInputPropertiesButton",
         {"inputName": media, "propertyName": ctx["media_button_property"]},
         [S, STATUS_INVALID_REQUEST_FIELD, STATUS_RESOURCE_NOT_FOUND]),
        # media inputs
        ("GetMediaInputStatus", {"inputName": media}, [S]),
        ("SetMediaInputCursor", {"inputName": media,
                                 "mediaCursor": 0}, statey),
        ("OffsetMediaInputCursor", {"inputName": media,
                                    "mediaCursorOffset": 0}, statey),
        ("TriggerMediaInputAction",
         {"inputName": media,
          "mediaAction": "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_STOP"}, statey),
        # outputs (status/settings reads; lifecycle actuators run in the tail)
        # 604 when the host has no virtual camera output (no v4l2loopback on
        # CI): the documented "VirtualCam is not available." answer.
        ("GetVirtualCamStatus", {}, [S, STATUS_INVALID_RESOURCE_STATE]),
        ("GetReplayBufferStatus", {},
         [S, STATUS_INVALID_RESOURCE_STATE]),
        ("GetLastReplayBufferReplay", {}, [S,
          STATUS_INVALID_RESOURCE_STATE, STATUS_RESOURCE_NOT_FOUND]),
        ("GetOutputList", {}, [S]),
        ("GetOutputStatus", {"outputName": out}, ok_or_missing),
        ("GetOutputSettings", {"outputName": out}, ok_or_missing),
        ("SetOutputSettings",
         {"outputName": out, "outputSettings": {}}, ok_or_missing),
        # record: a lifecycle order (start -> pause -> resume -> extras ->
        # stop). Codes reflect each call's state at run time.
        ("GetRecordStatus", {}, [S]),
        ("StartRecord", {}, [S, STATUS_OUTPUT_RUNNING,
                             STATUS_RESOURCE_CREATION_FAILED,
                             STATUS_RESOURCE_ACTION_FAILED,
                             STATUS_CANNOT_ACT]),
        ("PauseRecord", {}, [S, STATUS_OUTPUT_NOT_RUNNING,
                             STATUS_INVALID_RESOURCE_STATE,
                             STATUS_CANNOT_ACT]),
        ("ResumeRecord", {}, [S, STATUS_OUTPUT_NOT_RUNNING,
                              STATUS_INVALID_RESOURCE_STATE,
                              STATUS_OUTPUT_PAUSED,
                              STATUS_OUTPUT_NOT_PAUSED,
                              STATUS_CANNOT_ACT]),
        ("ToggleRecordPause", {}, [S, STATUS_OUTPUT_NOT_RUNNING,
                                   STATUS_INVALID_RESOURCE_STATE,
                                   STATUS_CANNOT_ACT]),
        ("SplitRecordFile", {}, [S, STATUS_OUTPUT_NOT_RUNNING,
                                 STATUS_INVALID_RESOURCE_STATE,
                                 STATUS_REQUEST_PROCESSING_FAILED,
                                 STATUS_CANNOT_ACT]),
        ("CreateRecordChapter", {"chapterName": "t4"},
         [S, STATUS_OUTPUT_NOT_RUNNING, STATUS_INVALID_RESOURCE_STATE,
          STATUS_REQUEST_PROCESSING_FAILED, STATUS_CANNOT_ACT]),
        ("StopRecord", {}, [S, STATUS_OUTPUT_NOT_RUNNING,
                            STATUS_CANNOT_ACT]),
        ("ToggleRecord", {}, [S, STATUS_OUTPUT_RUNNING,
                              STATUS_OUTPUT_NOT_RUNNING,
                              STATUS_RESOURCE_CREATION_FAILED,
                              STATUS_RESOURCE_ACTION_FAILED,
                              STATUS_CANNOT_ACT]),
        # scene items
        ("GetSceneItemList", {"sceneName": scene}, [S]),
        ("GetGroupSceneItemList", {"sceneName": ctx["group_scene"]},
         [S, STATUS_RESOURCE_NOT_FOUND, STATUS_INVALID_RESOURCE_TYPE]),
        ("GetSceneItemId", {"sceneName": scene,
                            "sourceName": "T4ColorRenamed"}, [S]),
        ("GetSceneItemSource", {"sceneName": scene,
                                "sceneItemId": item}, [S]),
        ("CreateSceneItem",
         {"sceneName": scene, "sourceName": media,
          "sceneItemEnabled": True}, [S]),
        ("RemoveSceneItem",
         {"sceneName": scene, "sceneItemId": ctx["temp_item_id"]},
         [S, STATUS_RESOURCE_NOT_FOUND]),
        ("DuplicateSceneItem",
         {"sceneName": scene, "sceneItemId": item,
          "destinationSceneName": scene_b}, [S]),
        ("GetSceneItemTransform", {"sceneName": scene,
                                   "sceneItemId": item}, [S]),
        ("SetSceneItemTransform",
         {"sceneName": scene, "sceneItemId": item,
          "sceneItemTransform": {"positionX": 10, "positionY": 10}}, [S]),
        ("GetSceneItemEnabled", {"sceneName": scene,
                                 "sceneItemId": item}, [S]),
        ("SetSceneItemEnabled",
         {"sceneName": scene, "sceneItemId": item,
          "sceneItemEnabled": False}, [S]),
        ("GetSceneItemLocked", {"sceneName": scene,
                                "sceneItemId": item}, [S]),
        ("SetSceneItemLocked",
         {"sceneName": scene, "sceneItemId": item,
          "sceneItemLocked": True}, [S]),
        ("GetSceneItemIndex", {"sceneName": scene,
                               "sceneItemId": item}, [S]),
        ("SetSceneItemIndex",
         {"sceneName": scene, "sceneItemId": item,
          "sceneItemIndex": 0}, [S]),
        ("GetSceneItemBlendMode", {"sceneName": scene,
                                   "sceneItemId": item}, [S]),
        ("SetSceneItemBlendMode",
         {"sceneName": scene, "sceneItemId": item,
          "sceneItemBlendMode": "OBS_BLEND_NORMAL"}, [S]),
        # scenes
        ("GetSceneList", {}, [S]),
        ("GetGroupList", {}, [S]),
        ("GetCurrentProgramScene", {}, [S]),
        ("SetCurrentProgramScene", {"sceneName": scene}, [S]),
        ("GetCurrentPreviewScene", {}, [S,
          STATUS_INVALID_RESOURCE_STATE,
          STATUS_STUDIO_MODE_NOT_ACTIVE]),
        ("SetCurrentPreviewScene", {"sceneName": scene_b}, [S,
          STATUS_INVALID_RESOURCE_STATE,
          STATUS_STUDIO_MODE_NOT_ACTIVE]),
        ("CreateScene", {"sceneName": "T4SceneC"},
         [S, STATUS_RESOURCE_ALREADY_EXISTS]),
        ("RemoveScene", {"sceneName": "T4SceneRemove"},
         [S, STATUS_RESOURCE_NOT_FOUND]),
        ("SetSceneName", {"sceneName": "T4SceneC",
                          "newSceneName": "T4SceneCRenamed"}, [S]),
        ("GetSceneSceneTransitionOverride", {"sceneName": scene}, [S]),
        ("SetSceneSceneTransitionOverride",
         {"sceneName": scene, "transitionName": trans,
          "transitionDuration": 250}, [S]),
        # sources
        ("GetSourceActive", {"sourceName": "T4ColorRenamed"}, [S]),
        ("GetSourceScreenshot",
         {"sourceName": "T4ColorRenamed", "imageFormat": "png",
          "imageWidth": 64, "imageHeight": 64},
         [S, STATUS_RESOURCE_ACTION_FAILED,
          STATUS_REQUEST_PROCESSING_FAILED]),
        ("SaveSourceScreenshot",
         {"sourceName": "T4ColorRenamed", "imageFormat": "png",
          "imageFilePath": ctx["screenshot_path"],
          "imageWidth": 64, "imageHeight": 64},
         [S, STATUS_RESOURCE_ACTION_FAILED,
          STATUS_REQUEST_PROCESSING_FAILED]),
        ("GetStreamStatus", {}, [S]),
        ("SendStreamCaption", {"captionText": "hi"},
         [S, STATUS_OUTPUT_NOT_RUNNING, STATUS_INVALID_RESOURCE_STATE,
          STATUS_CANNOT_ACT]),
        # transitions
        ("GetTransitionKindList", {}, [S]),
        ("GetSceneTransitionList", {}, [S]),
        ("GetCurrentSceneTransition", {}, [S]),
        ("SetCurrentSceneTransition", {"transitionName": trans}, [S]),
        ("SetCurrentSceneTransitionDuration",
         {"transitionDuration": 250}, [S]),
        ("SetCurrentSceneTransitionSettings",
         {"transitionSettings": {}},
         [S, STATUS_RESOURCE_NOT_CONFIGURABLE]),
        ("GetCurrentSceneTransitionCursor", {}, [S]),
        ("TriggerStudioModeTransition", {},
         [S, STATUS_INVALID_RESOURCE_STATE, STATUS_CANNOT_ACT,
          STATUS_STUDIO_MODE_NOT_ACTIVE]),
        ("SetTBarPosition", {"position": 0.5, "release": True},
         [S, STATUS_INVALID_RESOURCE_STATE, STATUS_CANNOT_ACT,
          STATUS_STUDIO_MODE_NOT_ACTIVE]),
        # ui
        ("GetStudioModeEnabled", {}, [S]),
        ("SetStudioModeEnabled", {"studioModeEnabled": True}, [S]),
        ("OpenInputPropertiesDialog",
         {"inputName": "T4ColorRenamed"}, [S]),
        ("OpenInputFiltersDialog",
         {"inputName": "T4ColorRenamed"}, [S]),
        ("OpenInputInteractDialog",
         {"inputName": "T4ColorRenamed"},
         [S, STATUS_INVALID_RESOURCE_TYPE, STATUS_CANNOT_ACT,
          STATUS_INVALID_RESOURCE_STATE]),
        ("GetMonitorList", {}, [S]),
        ("OpenVideoMixProjector",
         {"videoMixType": "OBS_WEBSOCKET_VIDEO_MIX_TYPE_PREVIEW",
          "monitorIndex": -1}, [S, STATUS_INVALID_REQUEST_FIELD]),
        ("OpenSourceProjector",
         {"sourceName": "T4ColorRenamed", "monitorIndex": -1},
         [S, STATUS_INVALID_REQUEST_FIELD]),
        # Collection/profile mutations are last: they switch the active
        # scene collection, invalidating every seeded scene/input name.
        ("CreateSceneCollection",
         {"sceneCollectionName": "T4Collection"},
         [S, STATUS_RESOURCE_ALREADY_EXISTS]),
        ("CreateProfile", {"profileName": "T4Profile"},
         [S, STATUS_RESOURCE_ALREADY_EXISTS]),
        ("RemoveProfile", {"profileName": "T4Profile"},
         [S, STATUS_RESOURCE_NOT_FOUND, STATUS_CANNOT_ACT]),
    ]


def lifecycle_tail(ctx):
    """Output/stream actuator calls that can wedge the request thread while
    an output connect attempt unwinds. Run last, one fresh client each."""
    out = ctx["output_name"]
    act_fail = [S, STATUS_RESOURCE_ACTION_FAILED,
                STATUS_REQUEST_PROCESSING_FAILED,
                STATUS_OUTPUT_NOT_RUNNING, STATUS_OUTPUT_RUNNING,
                STATUS_OUTPUT_PAUSED, STATUS_OUTPUT_NOT_PAUSED,
                STATUS_INVALID_RESOURCE_STATE,
                STATUS_RESOURCE_NOT_FOUND, STATUS_CANNOT_ACT,
                STATUS_RESOURCE_CREATION_FAILED]
    return [
        ("ToggleReplayBuffer", {}, act_fail),
        ("StartReplayBuffer", {}, act_fail),
        ("StopReplayBuffer", {}, act_fail),
        ("SaveReplayBuffer", {}, act_fail),
        ("ToggleOutput", {"outputName": out}, act_fail),
        ("StartOutput", {"outputName": out}, act_fail),
        ("StopOutput", {"outputName": out}, act_fail, 60.0),
        ("ToggleVirtualCam", {}, act_fail),
        ("StartVirtualCam", {}, act_fail),
        ("StopVirtualCam", {}, act_fail, 60.0),
        ("StartStream", {}, act_fail),
        ("ToggleStream", {}, act_fail),
        ("StopStream", {}, act_fail, 90.0),
    ]


async def seed_resources(c, ctx):
    """Create the resources the coverage matrix needs, via the wire."""
    r = await c.request("GetSceneCollectionList")
    ctx["scene_collection"] = (
        r.get("d", {}).get("responseData", {})
        .get("sceneCollections", [{}])[0]
        if isinstance(
            r.get("d", {}).get("responseData", {})
            .get("sceneCollections", []), list)
        and r["d"]["responseData"]["sceneCollections"]
        else "default")
    r = await c.request("GetProfileList")
    ctx["profile"] = (
        r.get("d", {}).get("responseData", {})
        .get("currentProfileName", "default"))

    async def must(req_type, data):
        r = await c.request(req_type, data)
        st = resp_status(r)
        if st.get("code") != STATUS_SUCCESS:
            raise RuntimeError(
                f"seed {req_type} failed: {st}")
        return r

    await must("CreateScene", {"sceneName": ctx["scene"]})
    await must("CreateScene", {"sceneName": ctx["scene_b"]})
    await must("CreateScene", {"sceneName": "T4SceneRemove"})
    await must("CreateInput", {
        "sceneName": ctx["scene"], "inputName": ctx["color"],
        "inputKind": "color_source_v3",
        "inputSettings": {"color": 4294901760}})
    await must("CreateInput", {
        "sceneName": ctx["scene"], "inputName": "T4TempInput",
        "inputKind": "color_source_v3"})
    # A media input kind: prefer ffmpeg_source, fall back to any kind whose
    # name contains 'media' for portability across builds.
    kind = "ffmpeg_source"
    r = await c.request("CreateInput", {
        "sceneName": ctx["scene"], "inputName": ctx["media"],
        "inputKind": kind,
        "inputSettings": {"local_file": "/nonexistent-t4.mp4",
                          "is_local_file": True}})
    if resp_status(r).get("code") != STATUS_SUCCESS:
        r = await c.request("GetInputKindList")
        kinds = (r.get("d", {}).get("responseData", {})
                 .get("inputKinds", []))
        alt = next((k for k in kinds if "media" in k.lower()
                    or "ffmpeg" in k.lower() or "vlc" in k.lower()), None)
        if alt is None:
            raise RuntimeError(
                f"no usable media input kind; CreateInput failed and "
                f"kinds={kinds}")
        kind = alt
        await must("CreateInput", {
            "sceneName": ctx["scene"], "inputName": ctx["media"],
            "inputKind": kind})
    ctx["media_kind"] = kind
    await must("CreateSourceFilter", {
        "sourceName": ctx["color"], "filterName": ctx["filter_name"],
        "filterKind": "color_filter"})

    r = await c.request("GetSceneItemId", {
        "sceneName": ctx["scene"], "sourceName": ctx["color"]})
    ctx["scene_item_id"] = (
        r.get("d", {}).get("responseData", {}).get("sceneItemId", 1))

    r = await c.request("GetSceneItemList", {"sceneName": ctx["scene"]})
    items = r.get("d", {}).get("responseData", {}).get("sceneItems", [])
    for it in items:
        if it.get("sourceName") == "T4TempInput":
            ctx["temp_item_id"] = it.get("sceneItemId")
    ctx.setdefault("temp_item_id", 9999)

    r = await c.request("GetSceneTransitionList")
    transitions = (r.get("d", {}).get("responseData", {})
                   .get("transitions", []))
    ctx["transition_name"] = (
        transitions[0]["transitionName"] if transitions else "Fade")

    r = await c.request("GetHotkeyList")
    hotkeys = (r.get("d", {}).get("responseData", {})
               .get("hotkeys", []))
    # Only provably inert hotkeys are eligible: anything that could start,
    # stop, toggle or otherwise actuate outputs/scenes/UI is excluded so a
    # trigger cannot change global state mid-suite.
    dangerous = ("stream", "record", "virtualcam", "replay",
                 "studiomode", "screenshot", "exit", "remove", "start",
                 "stop", "toggle", "transition", "fullscreen", "projector",
                 "pause", "save", "enable", "disable", "action", "output",
                 "mixer", "scene", "refresh", "vanish", "force")
    safe = [h for h in hotkeys
            if not any(d in h.lower() for d in dangerous)]
    # If nothing is provably inert, a nonexistent name still exercises the
    # request type and returns the documented ResourceNotFound status.
    ctx["hotkey_name"] = safe[0] if safe else "T4NoSuchHotkey"

    r = await c.request("GetOutputList")
    outputs = r.get("d", {}).get("responseData", {}).get("outputs", [])
    ctx["output_name"] = outputs[0]["outputName"] if outputs else "rtmp_output"

    # Empty server: StartStream answers a fast error instead of a blocking
    # connect loop to an unreachable endpoint.
    ctx["stream_rtmp_settings"] = {
        "bwtest": False, "server": "", "key": "tier4"}
    ctx["record_dir"] = tempfile.mkdtemp(prefix="obs-tier4-rec-")
    ctx["screenshot_path"] = os.path.join(ctx["record_dir"], "t4.png")
    ctx["group_scene"] = "T4GroupScene"
    ctx["media_list_property"] = "input_format"
    ctx["media_button_property"] = "refresh"

    # Enable studio mode (via the wire) so preview/transition requests
    # exercise their real success path.
    await c.request("SetStudioModeEnabled", {"studioModeEnabled": True})


async def test_full_coverage():
    c, _ = await new_identified_client()
    ctx = {
        "scene": "T4Scene",
        "scene_b": "T4SceneB",
        "color": "T4Color",
        "media": "T4Media",
        "filter_name": "T4Filter",
    }
    await seed_resources(c, ctx)

    # Type-validation path against a real input name (before the matrix's
    # collection mutations invalidate names).
    resp = await c.request("SetInputVolume",
                           {"inputName": ctx["media"],
                            "inputVolumeMul": "loud"})
    check_response("err:invalid-field-type-volume", resp, "SetInputVolume",
                   [STATUS_INVALID_REQUEST_FIELD_TYPE,
                    STATUS_INVALID_REQUEST_FIELD])

    covered = 0
    seen = set()
    for entry in coverage_matrix(ctx):
        request_type, data, codes = entry[0], entry[1], entry[2]
        timeout = entry[3] if len(entry) > 3 else 15.0
        resp = None
        try:
            resp = await c.request(request_type, data, timeout=timeout)
        except Exception:
            # OBS can stall the request thread transiently (output connect
            # attempts, media probes). Reconnect and retry once.
            try:
                await c.close_conn()
            except Exception:
                pass
            try:
                c, _ = await new_identified_client()
                resp = await c.request(request_type, data, timeout=timeout)
            except Exception as e2:
                check(f"req:{request_type}", False,
                      f"{type(e2).__name__}: {e2}")
                continue
        st = resp_status(resp)
        check_response(f"req:{request_type}", resp, request_type, codes)
        covered += 1
        seen.add(request_type)

    # Lifecycle actuators: outputs can wedge the request thread while a
    # connect attempt unwinds, so each runs on a fresh client and a conn
    # drop only fails its own check. StopStream gets time to unwind.
    for entry in lifecycle_tail(ctx):
        request_type, data, codes = entry[0], entry[1], entry[2]
        timeout = entry[3] if len(entry) > 3 else 20.0
        tc = None
        try:
            tc, _ = await new_identified_client()
            resp = await tc.request(request_type, data, timeout=timeout)
            check_response(f"req:{request_type}", resp, request_type, codes)
            seen.add(request_type)
        except Exception as e:
            check(f"req:{request_type}", False, f"{type(e).__name__}: {e}")
        finally:
            if tc is not None:
                await tc.close_conn()
        covered += 1

    await c.close_conn()
    return covered, seen


# ---------------------------------------------------------------------------
# Auth-required phase
# ---------------------------------------------------------------------------

async def test_auth_handshake():
    # correct password
    hello = None
    for _ in range(4):
        try:
            c = ObsWsClient(URI)
            hello = await c.connect()
            if hello is not None:
                break
        except Exception:
            hello = None
        await asyncio.sleep(3)
    assert hello is not None, "no Hello from auth server"
    auth = hello.get("d", {}).get("authentication", {})
    ok = (hello.get("op") == 0
          and "salt" in auth and "challenge" in auth)
    check("auth:hello carries challenge", ok, json.dumps(hello)[:200])
    await c.identify(password=PASSWORD, auth_challenge=auth)
    ident = await c.wait_op(2)
    check("auth:correct-password identifies",
          ident.get("op") == 2, json.dumps(ident)[:200])
    # The server accepts connections before the frontend finishes loading
    # and answers 207 (NotReady) until then; wait that out.
    for _ in range(120):
        resp = await c.request("GetVersion")
        if resp_status(resp).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    check_response("auth:authed-request", resp, "GetVersion", [S])
    await c.close_conn()

    # wrong password
    c2 = ObsWsClient(URI)
    hello = await c2.connect()
    await c2.identify(password="wrong-password",
                      auth_challenge=hello["d"]["authentication"])
    await asyncio.sleep(2)
    await c2.close_conn()
    check("auth:wrong-password closes 4009",
          c2.close.code == CLOSE_AUTHENTICATION_FAILED,
          f"close={c2.close}")

    # identify without authentication field
    c3 = ObsWsClient(URI)
    hello = await c3.connect()
    await c3.identify()
    await asyncio.sleep(2)
    await c3.close_conn()
    check("auth:no-auth-field closes 4009",
          c3.close.code == CLOSE_AUTHENTICATION_FAILED,
          f"close={c3.close}")

    # request before identify under auth
    c4 = ObsWsClient(URI)
    await c4.connect()
    await c4.ws.send(json.dumps(
        {"op": 6, "d": {"requestType": "GetVersion", "requestId": "x"}}))
    await asyncio.sleep(2)
    await c4.close_conn()
    check("auth:request-before-identify closes 4007",
          c4.close.code == CLOSE_NOT_IDENTIFIED,
          f"close={c4.close}")


# ---------------------------------------------------------------------------
# Entrypoint
# ---------------------------------------------------------------------------

PROTOCOL_JSON = os.path.normpath(os.path.join(
    os.path.dirname(__file__), "..", "..", "plugins", "obs-websocket",
    "docs", "generated", "protocol.json"))


def documented_request_types():
    try:
        with open(PROTOCOL_JSON) as f:
            proto = json.load(f)
        return [r["requestType"] for r in proto.get("requests", [])]
    except OSError:
        return []


def documented_response_fields(request_type):
    try:
        with open(PROTOCOL_JSON) as f:
            proto = json.load(f)
    except OSError:
        return []
    for r in proto.get("requests", []):
        if r["requestType"] == request_type:
            return [v["valueName"] for v in r.get("responseFields", [])]
    return []


async def test_gpu_acceleration_software(log_path):
    """obs-rust/obs-studio#846: with OpenGL forced onto llvmpipe, GetStats'
    gpuAcceleration must not report green, and the log must carry the
    startup warning. The field is null when the frontend does not provide
    the status (a build without rust/obs-gpu-status); the check then only
    asserts the documented key is present."""
    if "gpuAcceleration" not in documented_response_fields("GetStats"):
        print("  (gpuAcceleration not documented; skipped)", flush=True)
        return
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    data = {}
    for _ in range(120):
        r = await c.request("GetStats")
        if resp_status(r).get("code") != 207:
            data = r.get("d", {}).get("responseData", {})
            break
        await asyncio.sleep(0.5)
    await c.close_conn()
    check("stats:gpuAcceleration present", "gpuAcceleration" in data,
          json.dumps(data)[:300])
    gpu = data.get("gpuAcceleration")
    if gpu is None:
        print("  (gpuAcceleration is null: no status provider)", flush=True)
        return
    check("stats:gpuAcceleration shape",
          isinstance(gpu, dict)
          and gpu.get("state") in ("green", "yellow", "red")
          and isinstance(gpu.get("detectedGpus"), list)
          and isinstance(gpu.get("summary"), str)
          and isinstance(gpu.get("causes"), list)
          # The frontend read a real adapter, not gs_get_device_name()'s
          # API name (#929, #943).
          and gpu.get("adapterIsApiName") is False,
          json.dumps(gpu)[:400])
    check("stats:gpuAcceleration quotes the adapter log line",
          any("Loading up OpenGL on adapter" in line
              for line in gpu.get("logLines") or []),
          json.dumps(gpu.get("logLines"))[:400])
    check("stats:gpuAcceleration not green on llvmpipe",
          gpu.get("state") in ("yellow", "red"), json.dumps(gpu)[:400])
    with open(log_path, errors="replace") as f:
        log = f.read()
    check("log:GPU acceleration startup warning",
          "GPU acceleration: YELLOW" in log or "GPU acceleration: RED" in log,
          "no 'GPU acceleration: YELLOW/RED' line in the OBS log")


def obs_pids(server):
    """PIDs of the OBS binary in the server's process group (xvfb-run's child)."""
    want = os.path.realpath(shutil.which(server.obs_bin) or server.obs_bin)
    pids = []
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            if os.getpgid(int(d)) != server.proc.pid:
                continue
            if os.path.realpath(f"/proc/{d}/exe") == want:
                pids.append(int(d))
        except OSError:
            continue
    return pids


def install_gdb():
    """The CI runner image has no gdb: get it once a run hangs, not before."""
    limit = ["sudo", "-n", "timeout", "-k", "5", "90", "apt-get"]
    if not os.environ.get("GITHUB_ACTIONS") or not shutil.which("sudo"):
        return
    for args in (["update", "-qq"], ["install", "-y", "-qq", "--no-install-recommends", "gdb"]):
        subprocess.run([*limit, *args], stdout=subprocess.DEVNULL, check=False)


def thread_stacks(pid):
    """The stacks of all threads of a process that hangs, as text.

    gdb needs sudo to attach to a process that is not its child under
    ptrace_scope=1. `timeout` runs below sudo: a limit on sudo would leave the
    root gdb alive, and OBS stopped (as in rust/tools/sanitize/sanitize.py).
    """
    if not shutil.which("gdb"):
        install_gdb()
    if not shutil.which("gdb"):
        return "gdb is not installed: no stacks\n"
    gdb = ["timeout", "-k", "5", "90", "gdb", "-batch", "-ex", "set pagination off",
           "-ex", "info threads", "-ex", "thread apply all bt 64", "-p", str(pid)]
    out = ""
    for command in ([["sudo", "-n", *gdb]] if shutil.which("sudo") else []) + [gdb]:
        run = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, check=False)
        out = run.stdout.decode(errors="replace")
        # 124 and 137 are the limit: keep what gdb wrote, a second one is as slow.
        if run.returncode in (0, 124, 137):
            break
    return out


def pids_left_after_sigterm(server):
    """obs_pids() after the time OBS had to quit. What is left hangs, and the
    phase kills it next: print where it waits while it still exists (#7879)."""
    pids = obs_pids(server)
    for pid in pids:
        print(f"--- stacks of obs {pid}, still running after SIGTERM ---", flush=True)
        print(thread_stacks(pid) + "--- end stacks ---", flush=True)
    if pids:
        server.dump_log(60)
    return pids


def test_one_libsrt_mapped(server):
    """One libsrt in the OBS process. obs-ffmpeg's SRT output links libsrt,
    and FFmpeg's libavformat (srt:// Media Sources) links it too. If they
    are two builds (Ubuntu's libsrt.so.1.5, OpenSSL, and
    libsrt-gnutls.so.1.5, which Ubuntu's FFmpeg uses), both copies are
    loaded: their C++ globals resolve to one copy, both copies' destructors
    free them, and OBS aborts on quit after any SRT use."""
    if not os.path.exists("/proc/self/maps"):
        print("  (no /proc: libsrt check skipped)", flush=True)
        return
    pids = obs_pids(server)
    check("libs:OBS process found", bool(pids), f"no {server.obs_bin} process")
    libs = set()
    for pid in pids:
        with open(f"/proc/{pid}/maps") as f:
            for line in f:
                parts = line.split()
                if len(parts) >= 6 and os.path.basename(parts[5]).startswith("libsrt"):
                    libs.add(os.path.realpath(parts[5]))
    print(f"  libsrt mapped into OBS: {' '.join(sorted(libs)) or 'none'}", flush=True)
    check("libs:exactly one libsrt mapped into OBS", len(libs) == 1,
          f"{len(libs)} mapped: {' '.join(sorted(libs)) or 'none'}")


async def test_stats_rescale_output():
    """GetStats must count the frames of a recording encoder that rescales
    the output (Settings > Output > Recording > Rescale Output). Such an
    encoder renders from a mix of its own, so the main video_t counts
    nothing while it records; OBS's Stats dock uses
    obs_get_video_frame_counts(), which includes those mixes."""
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    # The server accepts connections before the frontend finishes loading
    # and answers 207 (NotReady) until then; wait that out.
    for _ in range(120):
        r = await c.request("StartRecord")
        if resp_status(r).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    check("stats:rescaled recording starts",
          resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    active = False
    deadline = time.time() + 15
    while time.time() < deadline and not active:
        r = await c.request("GetRecordStatus")
        active = r.get("d", {}).get("responseData", {}).get("outputActive")
        await asyncio.sleep(0.25)
    await asyncio.sleep(3)
    r = await c.request("GetStats")
    data = r.get("d", {}).get("responseData", {})
    total = data.get("outputTotalFrames")
    skipped = data.get("outputSkippedFrames")
    # 30 fps for about 3 s: a recording that counts gives ~90 frames.
    check("stats:outputTotalFrames counts a rescaled recording",
          active and isinstance(total, int) and total >= 30,
          f"recording active={active} outputSkippedFrames={skipped} "
          f"outputTotalFrames={total}")
    check("stats:outputSkippedFrames <= outputTotalFrames",
          isinstance(skipped, int) and isinstance(total, int)
          and skipped <= total,
          f"{skipped} / {total}")
    await c.request("StopRecord", timeout=60.0)
    deadline = time.time() + 30
    while time.time() < deadline and active:
        r = await c.request("GetRecordStatus")
        active = r.get("d", {}).get("responseData", {}).get("outputActive")
        await asyncio.sleep(0.25)
    await c.close_conn()


# Advanced output, recording at 640x360 from a 1280x720 canvas, rescaled on
# the GPU (RecRescaleFilter 2 = bilinear), x264.
RESCALE_PROFILE = {
    "Video": {"BaseCX": "1280", "BaseCY": "720", "OutputCX": "1280",
              "OutputCY": "720", "FPSType": "0", "FPSCommon": "30"},
    "Output": {"Mode": "Advanced"},
    "AdvOut": {"RecType": "Standard", "RecEncoder": "obs_x264",
               "RecFormat2": "mkv", "RecTracks": "1",
               "RecRescaleFilter": "2", "RecRescaleRes": "640x360"},
}


async def test_sigterm_while_recording(server, rec_dir):
    """SIGTERM while recording must quit OBS and finish the recording, with
    "Show confirmation on exit while outputs are active" left on (the
    default). systemd, logind at shutdown and kill send SIGTERM, and nobody
    can answer the "exit anyway?" dialog for them: OBS stayed up recording
    until it was killed, which cut the file off and made the next start an
    unclean one (obs-rust/obs-studio#1402)."""
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    for _ in range(120):
        r = await c.request("StartRecord")
        if resp_status(r).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    check("sigterm:recording starts",
          resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    active = False
    deadline = time.time() + 15
    while time.time() < deadline and not active:
        r = await c.request("GetRecordStatus")
        active = r.get("d", {}).get("responseData", {}).get("outputActive")
        await asyncio.sleep(0.25)
    await asyncio.sleep(3)
    await c.close_conn()
    pids = obs_pids(server)
    check("sigterm:OBS process found", bool(pids), f"no {server.obs_bin} process")
    for pid in pids:
        os.kill(pid, signal.SIGTERM)
    deadline = time.time() + 30
    while time.time() < deadline and obs_pids(server):
        time.sleep(0.2)
    left = pids_left_after_sigterm(server)
    check("sigterm:OBS quits on SIGTERM while recording", active and not left,
          f"recording active={active}; still running 30 s after SIGTERM "
          f"(the exit confirmation dialog is open)" if left else "")
    files = [os.path.join(rec_dir, f) for f in os.listdir(rec_dir)]
    sizes = {os.path.basename(f): os.path.getsize(f) for f in files}
    duration = None
    probe = shutil.which("ffprobe")
    if probe and len(files) == 1 and not left:
        out = subprocess.run([probe, "-v", "error", "-show_entries", "format=duration",
                              "-of", "csv=p=0", files[0]], capture_output=True, text=True)
        try:
            duration = float(out.stdout.strip())
        except ValueError:
            duration = None
    check("sigterm:the recording is finished", len(files) == 1 and not left
          and (duration is None and probe is None or (duration or 0) >= 2.0),
          f"files={sizes} duration={duration}")


def test_sigterm_during_startup_dialog(server):
    """SIGTERM while a dialog that the main window opened during its startup
    is waiting (here "encoder missing": the profile names an encoder this
    build does not have) must quit OBS cleanly. SIGTERM was ignored there: the
    quit it requested ended nothing while the dialog's own event loop ran, and
    nothing at all before the main event loop had started."""
    pids = obs_pids(server)
    check("sigterm-startup:OBS process found", bool(pids), f"no {server.obs_bin} process")
    for pid in pids:
        os.kill(pid, signal.SIGTERM)
    deadline = time.time() + 30
    while time.time() < deadline and obs_pids(server):
        time.sleep(0.2)
    left = pids_left_after_sigterm(server)
    time.sleep(1)
    with open(server.log, errors="replace") as f:
        log = f.read()
    crashed = "Segmentation fault" in log or "Aborted" in log
    check("sigterm-startup:OBS quits on SIGTERM during the startup dialog",
          not left and not crashed and "Number of memory leaks" in log,
          "still running 30 s after SIGTERM" if left else
          ("OBS crashed" if crashed else "no clean shutdown in the log"))


def srt_udp_port():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def ffmpeg_with_srt():
    """The host ffmpeg, if it can call an SRT listener; else None."""
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        return None
    out = subprocess.run([ffmpeg, "-hide_banner", "-protocols"],
                         capture_output=True, text=True).stdout
    return ffmpeg if any(l.strip() == "srt" for l in out.splitlines()) else None


async def srt_stream_status(c):
    r = await c.request("GetStreamStatus")
    return r.get("d", {}).get("responseData", {})


async def start_srt_listener(c, port):
    """Settings > Stream: Custom, srt://127.0.0.1:port?mode=listener."""
    for _ in range(120):
        r = await c.request("SetStreamServiceSettings", {
            "streamServiceType": "rtmp_custom",
            "streamServiceSettings": {
                "server": f"srt://127.0.0.1:{port}?mode=listener", "key": ""}})
        if resp_status(r).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    r = await c.request("StartStream")
    return resp_status(r).get("code") == STATUS_SUCCESS, r


async def test_srt_listener_stop_while_reconnecting():
    """An SRT listener whose caller went away waits for the next caller
    (RECONNECTING). Stop Streaming there must stop the stream, and the UI
    thread must keep running. The stop joined the start thread, which waited
    for a caller with no way to be interrupted: the stream never stopped
    (upstream obsproject/obs-studio#12250)."""
    ffmpeg = ffmpeg_with_srt()
    if not ffmpeg:
        print("  (no ffmpeg with srt: SRT reconnect check skipped)", flush=True)
        return
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    port = srt_udp_port()
    ok, r = await start_srt_listener(c, port)
    check("srt:StartStream on a listener", ok, json.dumps(r)[:300])
    caller = subprocess.Popen(
        [ffmpeg, "-hide_banner", "-nostdin", "-loglevel", "error",
         "-i", f"srt://127.0.0.1:{port}?mode=caller", "-map", "0",
         "-c", "copy", "-f", "mpegts", "-y", os.devnull],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        start_new_session=True)
    try:
        active = False
        deadline = time.time() + 20
        while time.time() < deadline and not active:
            active = (await srt_stream_status(c)).get("outputActive")
            await asyncio.sleep(0.25)
        check("srt:the stream starts when a caller connects", active,
              "outputActive never became true")
        await asyncio.sleep(2)
    finally:
        caller.kill()
        caller.wait()
    reconnecting = False
    deadline = time.time() + 30
    while time.time() < deadline and not reconnecting:
        reconnecting = (await srt_stream_status(c)).get("outputReconnecting")
        await asyncio.sleep(0.25)
    check("srt:the listener reconnects after the caller left", reconnecting,
          "outputReconnecting never became true")
    # Let the reconnect start waiting for a caller again.
    await asyncio.sleep(4)
    r = await c.request("StopStream")
    check("srt:StopStream while reconnecting",
          resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    stopped = False
    deadline = time.time() + 10
    while time.time() < deadline and not stopped:
        try:
            st = await c.request("GetStreamStatus", timeout=2.0)
        except TimeoutError:
            continue
        data = st.get("d", {}).get("responseData", {})
        stopped = data.get("outputActive") is False and not data.get("outputReconnecting")
        await asyncio.sleep(0.25)
    check("srt:the stream stops within 10 s", stopped,
          "still active or reconnecting 10 s after StopStream")
    try:
        r = await c.request("GetSceneList", timeout=5.0)
        answers = resp_status(r).get("code") == STATUS_SUCCESS
    except TimeoutError:
        answers = False
    check("srt:UI thread still answers after the stop", answers,
          "GetSceneList timed out: the UI thread is stuck")
    await c.close_conn()


async def test_srt_listener_reconnect_cycles(server, cycles=8):  # noqa: C901
    """An SRT listener whose caller keeps leaving and calling again: OBS must
    survive every reconnect. The write thread of the dropped connection left
    its queued packets behind, and the next connection's write thread could
    write them before the new muxer had its header: FFmpeg divided by zero
    and OBS died with SIGFPE (obs-rust/obs-studio#1423)."""
    ffmpeg = ffmpeg_with_srt()
    if not ffmpeg:
        print("  (no ffmpeg with srt: SRT reconnect cycles skipped)", flush=True)
        return
    # A moving test pattern with sound at 2500 kbps: an empty scene's stream
    # is too small to leave packets queued when the connection drops.
    clip = os.path.join(server.home, "srt-clip.mkv")
    subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", "-y",
                    "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=10",
                    "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=10",
                    "-c:v", "libx264", "-preset", "veryfast", "-g", "30", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-b:a", "128k", clip], check=True)
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    for _ in range(120):
        r = await c.request("GetCurrentProgramScene")
        if resp_status(r).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    scene = r.get("d", {}).get("responseData", {}).get("currentProgramSceneName")
    r = await c.request("CreateInput", {
        "sceneName": scene, "inputName": "SRT clip", "inputKind": "ffmpeg_source",
        "inputSettings": {"is_local_file": True, "local_file": clip, "looping": True}})
    check("srt-cycles:test clip added", resp_status(r).get("code") == STATUS_SUCCESS,
          json.dumps(r)[:300])
    port = srt_udp_port()
    # First a stream that is stopped by the user, as in a session where the
    # stream was stopped before: that stop's time stays in stop_ts, and only
    # packets older than it are dropped while the output is stopping.
    ok, r = await start_srt_listener(c, port)
    caller = subprocess.Popen(
        [ffmpeg, "-hide_banner", "-nostdin", "-loglevel", "error",
         "-i", f"srt://127.0.0.1:{port}?mode=caller", "-map", "0",
         "-c", "copy", "-f", "mpegts", "-y", os.devnull],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        start_new_session=True)
    try:
        active = False
        deadline = time.time() + 20
        while time.time() < deadline and not active:
            active = (await srt_stream_status(c)).get("outputActive")
            await asyncio.sleep(0.25)
        await asyncio.sleep(2)
        await c.request("StopStream")
        deadline = time.time() + 10
        while time.time() < deadline and active:
            active = (await srt_stream_status(c)).get("outputActive")
            await asyncio.sleep(0.25)
    finally:
        caller.kill()
        caller.wait()
    check("srt-cycles:a first stream starts and stops", not active, "still active")
    await asyncio.sleep(1)
    ok, r = await start_srt_listener(c, port)
    check("srt-cycles:StartStream on a listener", ok, json.dumps(r)[:300])
    done = 0
    problem = ""
    for i in range(cycles):
        caller = subprocess.Popen(
            [ffmpeg, "-hide_banner", "-nostdin", "-loglevel", "error",
             "-i", f"srt://127.0.0.1:{port}?mode=caller", "-map", "0",
             "-c", "copy", "-f", "mpegts", "-y", os.devnull],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True)
        try:
            streaming = False
            deadline = time.time() + 20
            while time.time() < deadline and not streaming and obs_pids(server):
                try:
                    st = await srt_stream_status(c)
                except (TimeoutError, websockets.ConnectionClosed):
                    break
                streaming = st.get("outputActive") and not st.get("outputReconnecting")
                await asyncio.sleep(0.25)
            if streaming:
                await asyncio.sleep(2)
        finally:
            caller.kill()
            caller.wait()
        if not streaming:
            problem = f"cycle {i + 1}: " + ("OBS is gone" if not obs_pids(server)
                                            else "the caller never got the stream")
            break
        reconnecting = False
        deadline = time.time() + 30
        while time.time() < deadline and not reconnecting and obs_pids(server):
            try:
                reconnecting = (await srt_stream_status(c)).get("outputReconnecting")
            except (TimeoutError, websockets.ConnectionClosed):
                break
            await asyncio.sleep(0.25)
        if not reconnecting:
            problem = f"cycle {i + 1}: " + ("OBS is gone" if not obs_pids(server)
                                            else "no reconnect after the caller left")
            break
        done += 1
    with open(server.log, errors="replace") as f:
        log = f.read()
    crashed = not obs_pids(server) or "Floating point exception" in log
    check(f"srt-cycles:OBS survives {cycles} listener reconnects",
          done == cycles and not crashed,
          f"{done} of {cycles} done; {problem or 'OBS crashed'}")
    try:
        await c.request("StopStream", timeout=5.0)
        await c.close_conn()
    except Exception:
        pass


async def test_srt_listener_quit_while_waiting(server):
    """OBS must quit on SIGTERM while an SRT listener waits for its first
    caller. Destroying the output joined the start thread, which waited for
    a caller forever: OBS never quit."""
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    ok, r = await start_srt_listener(c, srt_udp_port())
    check("srt-quit:StartStream on a listener", ok, json.dumps(r)[:300])
    await asyncio.sleep(2)
    await c.close_conn()
    pids = obs_pids(server)
    check("srt-quit:OBS process found", bool(pids), f"no {server.obs_bin} process")
    for pid in pids:
        os.kill(pid, signal.SIGTERM)
    deadline = time.time() + 30
    while time.time() < deadline and obs_pids(server):
        time.sleep(0.2)
    left = pids_left_after_sigterm(server)
    time.sleep(1)
    with open(server.log, errors="replace") as f:
        log = f.read()
    check("srt-quit:OBS quits on SIGTERM while the listener waits",
          not left and "Number of memory leaks" in log,
          "still running 30 s after SIGTERM" if left else "no clean shutdown in the log")


async def run_shutdown_phase(obs_bin):
    """Simple output recording into a fresh folder, exit confirmation on."""
    home = tempfile.mkdtemp(prefix="obs-tier4-")
    rec_dir = os.path.join(home, "recordings")
    os.makedirs(rec_dir)
    profile = {
        "Video": {"BaseCX": "640", "BaseCY": "360", "OutputCX": "640",
                  "OutputCY": "360", "FPSType": "0", "FPSCommon": "30"},
        "Output": {"Mode": "Simple"},
        "SimpleOutput": {"FilePath": rec_dir, "RecFormat2": "mkv",
                         "RecQuality": "Small", "RecEncoder": "x264"},
    }
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile=profile, confirm_on_exit=True)
    server.start()
    try:
        print("== SIGTERM while recording ==", flush=True)
        await test_sigterm_while_recording(server, rec_dir)
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()

    wait_for_port_closed(PORT)
    server = ObsServer(obs_bin, PORT, password=None, profile={
        "Output": {"Mode": "Advanced"},
        "AdvOut": {"Encoder": "tier4_missing_encoder", "RecEncoder": "obs_x264",
                   "RecType": "Standard", "RecFilePath": rec_dir},
    })
    server.start()
    try:
        print("== SIGTERM during a startup dialog ==", flush=True)
        # The server listens before the main window finishes loading; the
        # "encoder missing" dialog opens a moment later.
        time.sleep(5)
        test_sigterm_during_startup_dialog(server)
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()


def record_dir_files(rec_dir):
    return sorted(f for f in os.listdir(rec_dir)
                  if os.path.isfile(os.path.join(rec_dir, f)))


def ffprobe_format_name(path):
    """The container ffprobe reports for a file, or None without ffprobe."""
    probe = shutil.which("ffprobe")
    if probe is None:
        return None
    out = subprocess.run([probe, "-v", "error", "-show_entries",
                          "format=format_name", "-of", "csv=p=0", path],
                         capture_output=True, text=True)
    return out.stdout.strip()


async def record_status_data(c):
    r = await c.request("GetRecordStatus")
    return r.get("d", {}).get("responseData", {})


async def request_when_ready(c, request_type, request_data=None):
    """A request, waiting out 207 NotReady while the frontend loads. Use it
    for the first request on a freshly started OBS (#6224)."""
    r = None
    for _ in range(120):
        r = await c.request(request_type, request_data=request_data)
        if resp_status(r).get("code") != 207:
            break
        await asyncio.sleep(0.5)
    return r


async def start_recording(c):
    """StartRecord, waiting out 207 NotReady while the frontend loads."""
    return await request_when_ready(c, "StartRecord")


async def record_once(c, seconds=2.0):
    """StartRecord, wait until it is active, record a moment, StopRecord and
    wait until it is inactive. Returns (StartRecord response, became active)."""
    r = await start_recording(c)
    active = False
    deadline = time.time() + 15
    while time.time() < deadline and not active:
        active = bool((await record_status_data(c)).get("outputActive"))
        await asyncio.sleep(0.25)
    if not active:
        return r, False
    await asyncio.sleep(seconds)
    await c.request("StopRecord", timeout=60.0)
    deadline = time.time() + 30
    while time.time() < deadline:
        if not (await record_status_data(c)).get("outputActive"):
            break
        await asyncio.sleep(0.25)
    return r, True


async def test_live_recformat_matches_container(c, rec_dir):
    """RecFormat2 changed while OBS runs (v5 SetProfileParameter) only takes
    effect at the next start: the recording output was built then, and
    mp4_output (hybrid_mp4) writes MP4 whatever the profile says now. The
    file must be named and written for the muxer in use, not for the new
    value (obs-rust/obs-studio#6078)."""
    before = set(record_dir_files(rec_dir))
    # The first request on a freshly started OBS (#6224).
    r = await request_when_ready(c, "SetProfileParameter", request_data={
        "parameterCategory": "SimpleOutput", "parameterName": "RecFormat2",
        "parameterValue": "mkv"})
    check("live-format:RecFormat2 set to mkv while OBS runs",
          resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    r, active = await record_once(c)
    new = [f for f in record_dir_files(rec_dir) if f not in before]
    check("live-format:the recording starts",
          resp_status(r).get("code") == STATUS_SUCCESS and active,
          json.dumps(r)[:300])
    check("live-format:the file is named for the muxer in use (mp4)",
          len(new) == 1 and new[0].endswith(".mp4"), f"files={new}")
    fmt = (ffprobe_format_name(os.path.join(rec_dir, new[0]))
           if len(new) == 1 else None)
    check("live-format:the file is an MP4",
          (fmt is not None and "mp4" in fmt)
          or (fmt is None and shutil.which("ffprobe") is None),
          f"format_name={fmt}")


async def test_persisted_recformat_container(c, rec_dir):
    """Positive control: the mkv RecFormat2 the live change saved applies
    once OBS restarts. ffmpeg_muxer picks its muxer from the extension, so
    the file is Matroska (obs-rust/obs-studio#6078)."""
    before = set(record_dir_files(rec_dir))
    r, active = await record_once(c)
    new = [f for f in record_dir_files(rec_dir) if f not in before]
    check("persisted-format:the recording starts", active, json.dumps(r)[:300])
    check("persisted-format:the file is named mkv",
          len(new) == 1 and new[0].endswith(".mkv"), f"files={new}")
    fmt = (ffprobe_format_name(os.path.join(rec_dir, new[0]))
           if len(new) == 1 else None)
    check("persisted-format:the file is Matroska",
          (fmt is not None and "matroska" in fmt)
          or (fmt is None and shutil.which("ffprobe") is None),
          f"format_name={fmt}")


async def test_live_recquality_still_records(c, rec_dir):
    """RecQuality Stream -> HQ while OBS runs: the HQ recording encoders only
    exist when the output was built for a non-Stream quality, so wiring the
    live value made obs_output_can_begin_data_capture refuse and recording
    never started, while StartRecord still answered 100
    (obs-rust/obs-studio#6078)."""
    r, active = await record_once(c)
    check("live-quality:the Stream-quality recording starts", active,
          json.dumps(r)[:300])
    before = set(record_dir_files(rec_dir))
    r = await c.request("SetProfileParameter", request_data={
        "parameterCategory": "SimpleOutput", "parameterName": "RecQuality",
        "parameterValue": "HQ"})
    check("live-quality:RecQuality set to HQ while OBS runs",
          resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    r, active = await record_once(c)
    new = [f for f in record_dir_files(rec_dir) if f not in before]
    sizes = {f: os.path.getsize(os.path.join(rec_dir, f)) for f in new}
    check("live-quality:the recording starts after the change", active,
          json.dumps(r)[:300])
    check("live-quality:a non-empty file is written",
          len(new) == 1 and all(size > 0 for size in sizes.values()),
          f"files={sizes}")


async def test_live_streamencoder_keeps_its_preset(c, rec_dir, log_path):
    """StreamEncoder changed while OBS runs: the streaming encoder object was
    built at startup, so the new value applies at the next start and its
    preset key must not be applied to the old encoder
    (obs-rust/obs-studio#6091)."""
    r, active = await record_once(c)
    check("live-encoder:the x264 recording starts before the change", active,
          json.dumps(r)[:300])

    for name, value in (("StreamEncoder", "nvenc"), ("NVENCPreset2", "p5")):
        r = await c.request("SetProfileParameter", request_data={
            "parameterCategory": "SimpleOutput", "parameterName": name,
            "parameterValue": value})
        check(f"live-encoder:{name} set to {value} while OBS runs",
              resp_status(r).get("code") == STATUS_SUCCESS,
              json.dumps(r)[:300])

    before = set(record_dir_files(rec_dir))
    r, active = await record_once(c)
    new = [f for f in record_dir_files(rec_dir) if f not in before]
    check("live-encoder:the recording starts after the change", active,
          json.dumps(r)[:300])
    check("live-encoder:a non-empty file is written",
          len(new) == 1 and
          os.path.getsize(os.path.join(rec_dir, new[0])) > 0,
          f"files={new}")

    with open(log_path, errors="replace") as f:
        log = f.read()
    check("live-encoder:the old encoder is not fed the new encoder's preset",
          "Invalid preset: p5" not in log, "log has Invalid preset: p5")
    check("live-encoder:the change is reported as applying after a restart",
          "Streaming encoder 'nvenc' applies after OBS restarts" in log,
          "log has no restart notice")


VIDEO_640X360 = {"BaseCX": "640", "BaseCY": "360", "OutputCX": "640",
                 "OutputCY": "360", "FPSType": "0", "FPSCommon": "30"}


async def run_live_output_phase(obs_bin):
    """RecFormat2 and RecQuality changed while OBS runs (v5
    SetProfileParameter): the recording output was built at startup, so the
    file must match the muxer it really uses, and a quality change must not
    keep the recording from starting (obs-rust/obs-studio#6078)."""
    home = tempfile.mkdtemp(prefix="obs-tier4-")
    rec_dir = os.path.join(home, "recordings")
    os.makedirs(rec_dir)
    profile = {
        "Video": dict(VIDEO_640X360),
        "Output": {"Mode": "Simple"},
        "SimpleOutput": {"FilePath": rec_dir, "RecFormat2": "hybrid_mp4",
                         "RecQuality": "Small", "RecEncoder": "x264",
                         "RecTracks": "1"},
    }
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile=profile)
    server.start()
    try:
        print("== live RecFormat2 change ==", flush=True)
        c, _ = await new_identified_client(subscriptions=SUB_NONE)
        try:
            await test_live_recformat_matches_container(c, rec_dir)
        finally:
            await c.close_conn()
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()

    # Restart on the same home: the profile now holds the mkv RecFormat2 that
    # the live change saved, and the output is built for it.
    wait_for_port_closed(PORT)
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home)
    server.start()
    try:
        print("== RecFormat2 after a restart ==", flush=True)
        c, _ = await new_identified_client(subscriptions=SUB_NONE)
        try:
            await test_persisted_recformat_container(c, rec_dir)
        finally:
            await c.close_conn()
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()

    home = tempfile.mkdtemp(prefix="obs-tier4-")
    rec_dir = os.path.join(home, "recordings")
    os.makedirs(rec_dir)
    profile = {
        "Video": dict(VIDEO_640X360),
        "Output": {"Mode": "Simple"},
        "SimpleOutput": {"FilePath": rec_dir, "RecFormat2": "mkv",
                         "RecQuality": "Stream", "RecEncoder": "x264",
                         "StreamEncoder": "x264", "RecTracks": "1"},
    }
    wait_for_port_closed(PORT)
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile=profile)
    server.start()
    try:
        print("== live RecQuality change ==", flush=True)
        c, _ = await new_identified_client(subscriptions=SUB_NONE)
        try:
            await test_live_recquality_still_records(c, rec_dir)
            await test_live_streamencoder_keeps_its_preset(c, rec_dir,
                                                           server.log)
        finally:
            await c.close_conn()
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()


# A Lua script that switches scenes from a timer while it also has a frontend
# event callback (obsproject/obs-studio#3385, obs-rust/obs-studio#1416).
# Script timers run on libobs's graphics thread, holding the scripting
# callback lock. obs_frontend_set_current_scene() waited there for the UI
# thread, and the UI thread, sending the scene change to the script's event
# callback, waited for that lock: OBS hung.
LUA_SCENE_SWITCH = """obs = obslua
local fired = false

function on_event(event)
	if event == obs.OBS_FRONTEND_EVENT_SCENE_CHANGED then
		print("tier4-lua: scene changed")
	end
end

function tick()
	if fired then
		return
	end
	fired = true
	obs.timer_remove(tick)
	local scenes = obs.obs_frontend_get_scenes()
	for _, scene in ipairs(scenes) do
		if obs.obs_source_get_name(scene) == "B" then
			print("tier4-lua: switching to B")
			obs.obs_frontend_set_current_scene(scene)
			print("tier4-lua: switch returned")
		end
	end
	obs.source_list_release(scenes)
end

function script_load(settings)
	obs.obs_frontend_add_event_callback(on_event)
	obs.timer_add(tick, 2000)
end
"""


def write_lua_scene_switch_collection(home):
    """Scene collection Tier4: scenes A (current) and B, with the script
    above loaded by the Scripts tool."""
    script = os.path.join(home, "scene-switch.lua")
    with open(script, "w") as f:
        f.write(LUA_SCENE_SWITCH)
    scenes = os.path.join(home, ".config", "obs-studio", "basic", "scenes")
    os.makedirs(scenes, exist_ok=True)
    collection = {
        "name": "Tier4", "current_scene": "A", "current_program_scene": "A",
        "scene_order": [{"name": "A"}, {"name": "B"}],
        "sources": [{"id": "scene", "versioned_id": "scene", "name": name,
                     "settings": {"items": []}} for name in ("A", "B")],
        "modules": {"scripts-tool": [{"path": script, "settings": {}}]},
    }
    with open(os.path.join(scenes, "Tier4.json"), "w") as f:
        json.dump(collection, f)


async def test_lua_timer_scene_switch(server):
    log = ""
    deadline = time.time() + 30
    while time.time() < deadline and "tier4-lua: switching to B" not in log:
        await asyncio.sleep(0.25)
        with open(server.log, errors="replace") as f:
            log = f.read()
    check("scripts:Lua timer reached obs_frontend_set_current_scene",
          "tier4-lua: switching to B" in log,
          "the script never ran: is Lua scripting in this build?")
    await asyncio.sleep(3)
    with open(server.log, errors="replace") as f:
        log = f.read()
    check("scripts:obs_frontend_set_current_scene from a Lua timer returns",
          "tier4-lua: switch returned" in log,
          "the script's timer is still inside obs_frontend_set_current_scene")
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    try:
        r = await c.request("GetCurrentProgramScene", timeout=10.0)
        name = r.get("d", {}).get("responseData", {}).get("sceneName")
        check("scripts:the scene the Lua timer picked is on program",
              name == "B", f"program scene {name!r}")
        r = await c.request("SetCurrentProgramScene", {"sceneName": "A"},
                            timeout=10.0)
        check("scripts:UI thread still answers after the switch",
              resp_status(r).get("code") == STATUS_SUCCESS, json.dumps(r)[:300])
    except TimeoutError as e:
        check("scripts:UI thread still answers after the switch", False,
              f"{e}: OBS hangs")
    finally:
        await c.close_conn()


async def run_scripts_phase(obs_bin):
    home = tempfile.mkdtemp(prefix="obs-tier4-")
    write_lua_scene_switch_collection(home)
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile={})
    server.start()
    try:
        print("== Lua timer scene switch ==", flush=True)
        await test_lua_timer_scene_switch(server)
    finally:
        server.stop()


async def run_shutdown_only(obs_bin):
    await run_shutdown_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


async def run_scripts_only(obs_bin):
    await run_scripts_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


async def run_live_output_only(obs_bin):
    await run_live_output_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


# The frontend's T-Bar API outside Studio Mode (upstream obsproject/obs-studio
# PR #13128). obs_frontend_get_tbar_position() read OBSBasic::tBar, and
# obs_frontend_release_tbar() ran OBSBasic::TBarReleased(), which reads it too.
# The T-Bar only exists while Studio Mode is on: before Studio Mode was ever
# on the pointer is unset, and after Studio Mode is turned off it points to
# the deleted slider. A plugin calling either at startup (Studio Mode off)
# crashed OBS. Plugins reach these functions only from C/C++ (they are not in
# the Lua and Python bindings), so the phase loads a small test plugin,
# tier4-tbar (test/cmocka/tier4_tbar_plugin.c), that calls them on
# obs-websocket vendor requests.

TBAR_PLUGIN = "tier4-tbar"


def install_test_plugin(home, plugin_dir, name):
    """Copy a test plugin into a fresh config's plugin folder."""
    so = os.path.join(plugin_dir, name + ".so")
    if not os.path.exists(so):
        return False
    dst = os.path.join(home, ".config", "obs-studio", "plugins", name,
                       "bin", "64bit")
    os.makedirs(dst, exist_ok=True)
    shutil.copy(so, os.path.join(dst, name + ".so"))
    return True


async def tbar_vendor(c, request_type):
    r = await c.request("CallVendorRequest", {
        "vendorName": TBAR_PLUGIN, "requestType": request_type,
        "requestData": {}}, timeout=10.0)
    return (resp_status(r).get("code"),
            r.get("d", {}).get("responseData", {}).get("responseData", {}))


async def ui_round_trip(c, enabled):
    """SetStudioModeEnabled runs on the UI thread and waits for it, so any
    T-Bar release queued before it has run when it returns."""
    r = await c.request("SetStudioModeEnabled",
                        {"studioModeEnabled": enabled}, timeout=10.0)
    return resp_status(r).get("code") == STATUS_SUCCESS


async def test_tbar_api_outside_studio_mode(server):
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    try:
        # Studio Mode has never been on.
        code, data = await tbar_vendor(c, "get_position")
        check("tbar:get position before Studio Mode was ever on",
              code == STATUS_SUCCESS and data.get("position") == 0,
              f"code={code} data={data}")
        code, _ = await tbar_vendor(c, "release")
        check("tbar:release before Studio Mode was ever on",
              code == STATUS_SUCCESS, f"code={code}")
        check("tbar:UI thread answers after the release",
              await ui_round_trip(c, False) and server.proc.poll() is None,
              "OBS died or the UI thread does not answer")

        # Studio Mode on, the T-Bar moved, Studio Mode off again: the T-Bar
        # is deleted.
        check("tbar:Studio Mode on", await ui_round_trip(c, True))
        r = await c.request("SetTBarPosition",
                            {"position": 0.5, "release": False})
        check("tbar:SetTBarPosition in Studio Mode",
              resp_status(r).get("code") == STATUS_SUCCESS,
              json.dumps(r)[:300])
        # SetTBarPosition moves the slider on the UI thread, after it
        # answers.
        for _ in range(20):
            code, data = await tbar_vendor(c, "get_position")
            if data.get("position") == 512:
                break
            await asyncio.sleep(0.1)
        check("tbar:get position in Studio Mode",
              code == STATUS_SUCCESS and data.get("position") == 512,
              f"code={code} data={data}")
        r = await c.request("SetTBarPosition", {"position": 1.0})
        check("tbar:SetTBarPosition to the end finishes the transition",
              resp_status(r).get("code") == STATUS_SUCCESS,
              json.dumps(r)[:300])
        check("tbar:Studio Mode off", await ui_round_trip(c, False))

        code, data = await tbar_vendor(c, "get_position")
        check("tbar:get position after Studio Mode was turned off",
              code == STATUS_SUCCESS and data.get("position") == 0,
              f"code={code} data={data}")
        code, _ = await tbar_vendor(c, "release")
        check("tbar:release after Studio Mode was turned off",
              code == STATUS_SUCCESS, f"code={code}")
        check("tbar:UI thread answers after the second release",
              await ui_round_trip(c, True) and server.proc.poll() is None,
              "OBS died or the UI thread does not answer")
    except (TimeoutError, ConnectionError, websockets.ConnectionClosed) as e:
        check("tbar:OBS keeps answering", False,
              f"{type(e).__name__}: {e} (OBS exit code {server.proc.poll()})")
    finally:
        await c.close_conn()


async def run_tbar_phase(obs_bin, plugin_dir):
    home = tempfile.mkdtemp(prefix="obs-tier4-")
    if not install_test_plugin(home, plugin_dir, TBAR_PLUGIN):
        check("tbar:test plugin built", False,
              f"no {TBAR_PLUGIN}.so in {plugin_dir}")
        return
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile={})
    server.start()
    try:
        print("== T-Bar API outside Studio Mode ==", flush=True)
        deadline = time.time() + 30
        log = ""
        while time.time() < deadline and \
                "[tier4-tbar] vendor requests registered" not in log:
            await asyncio.sleep(0.25)
            with open(server.log, errors="replace") as f:
                log = f.read()
        check("tbar:test plugin loaded",
              "[tier4-tbar] vendor requests registered" in log,
              "the plugin did not register its vendor requests")
        await test_tbar_api_outside_studio_mode(server)
        if server.proc.poll() is not None:
            server.report_failure()
    except BaseException:
        server.report_failure()
        raise
    finally:
        try:
            server.stop()
        except ProcessLookupError:
            pass  # OBS (and xvfb-run with it) already exited


# ---------------------------------------------------------------------------
# The source profiler's vendor requests (obs-rust/obs-studio#5947): the
# frontend registers vendor "obs-studio-rust" over the global procs of #5939.

PROFILER_VENDOR = "obs-studio-rust"
PROFILER_LOG = "obs-websocket vendor 'obs-studio-rust': source profiler runs"


async def profiler_vendor(c, request_type, data=None):
    r = await c.request("CallVendorRequest", {
        "vendorName": PROFILER_VENDOR, "requestType": request_type,
        "requestData": data or {}}, timeout=10.0)
    return (resp_status(r).get("code"),
            r.get("d", {}).get("responseData", {}).get("responseData", {}))


def profiler_finished_events(c):
    """The event data of this vendor's SourceProfilerRunFinished events."""
    found = []
    for e in c.events("VendorEvent"):
        data = e.get("d", {}).get("eventData", {})
        if data.get("vendorName") == PROFILER_VENDOR and \
                data.get("eventType") == "SourceProfilerRunFinished":
            found.append(data.get("eventData", {}))
    return found


async def wait_profiler_finished(c, timeout, seen=0):
    """The event data of the first SourceProfilerRunFinished after the first
    `seen` ones, or None."""
    deadline = asyncio.get_event_loop().time() + timeout
    while asyncio.get_event_loop().time() < deadline:
        found = profiler_finished_events(c)
        if len(found) > seen:
            return found[seen]
        await asyncio.sleep(0.05)
    return None


async def profiler_queue_run(c, server):
    """The frame queue of an async video source (obs-rust/obs-studio#5992):
    a media source playing a short clip has the queue fields; the color
    source has none. Needs a host ffmpeg to make the clip."""
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        print("  (no ffmpeg: profiler frame queue check skipped)", flush=True)
        return
    clip = os.path.join(server.home, "profiler-clip.mkv")
    subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", "-y",
                    "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=10",
                    "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=10",
                    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-b:a", "128k", clip], check=True)
    r = await c.request("CreateInput", {
        "sceneName": "T4Profiler", "inputName": "T4ProfilerClip",
        "inputKind": "ffmpeg_source",
        "inputSettings": {"is_local_file": True, "local_file": clip, "looping": True}})
    check("profiler:media clip added", resp_status(r).get("code") == STATUS_SUCCESS,
          json.dumps(r)[:300])
    # An audio filter on the clip (obs-rust/obs-studio#6015).
    r = await c.request("CreateSourceFilter", {
        "sourceName": "T4ProfilerClip", "filterName": "T4ProfilerGain",
        "filterKind": "gain_filter", "filterSettings": {"db": 0.0}})
    check("profiler:gain filter added", resp_status(r).get("code") == STATUS_SUCCESS,
          json.dumps(r)[:300])
    await asyncio.sleep(1.0)
    seen = len(profiler_finished_events(c))
    code, data = await profiler_vendor(c, "StartSourceProfilerRun", {"seconds": 2})
    check("profiler:a 2 s run with the clip starts",
          code == STATUS_SUCCESS and data.get("started") is True, f"code={code} data={data}")
    finished = await wait_profiler_finished(c, timeout=15.0, seen=seen)
    check("profiler:the clip run finishes", finished is not None,
          f"events={c.events('VendorEvent')}")
    code, data = await profiler_vendor(c, "GetSourceProfilerRunResults")
    sources = data.get("sources", [])
    clip_row = next((s for s in sources if s.get("name") == "T4ProfilerClip"), {})
    color_row = next((s for s in sources if s.get("name") == "T4ProfilerColor"), {})
    keys = ("queue_avg_milli", "queue_max", "dropped_frames", "refused_frames",
            "input_fps_milli", "rendered_fps_milli")
    check("profiler:the media source has its frame queue",
          code == STATUS_SUCCESS and all(isinstance(clip_row.get(k), int) for k in keys)
          and clip_row.get("input_fps_milli", 0) > 0,
          json.dumps(clip_row)[:600])
    # The audio queue (obs-rust/obs-studio#5996): the clip has sound.
    audio_keys = ("audio_queued_avg_ns", "audio_queued_max_ns", "audio_buffering_added_ns",
                  "audio_dropped_ns", "audio_restarts")
    check("profiler:the media source has its audio queue",
          all(isinstance(clip_row.get(k), int) for k in audio_keys),
          json.dumps(clip_row)[:600])
    # The audio filter time (obs-rust/obs-studio#6015): the gain filter
    # processed the clip's sound.
    gain_row = next((s for s in sources if s.get("name") == "T4ProfilerGain"), {})
    filter_keys = ("audio_filter_ns", "audio_filter_max_ns", "audio_filter_calls")
    check("profiler:the gain filter has its audio filter time",
          all(isinstance(gain_row.get(k), int) for k in filter_keys)
          and gain_row.get("audio_filter_calls", 0) > 0,
          json.dumps(gain_row)[:600])
    check("profiler:the media source has no audio filter time",
          "audio_filter_ns" not in clip_row, json.dumps(clip_row)[:600])
    check("profiler:the color source has no frame queue",
          bool(color_row) and "queue_max" not in color_row, json.dumps(color_row)[:400])
    plugin = next((p for p in data.get("plugins", [])
                   if p.get("plugin") == clip_row.get("plugin")), {})
    check("profiler:the media plugin has its queue",
          all(isinstance(plugin.get(k), int)
              for k in ("queue_max", "dropped_frames", "refused_frames")),
          json.dumps(plugin)[:400])
    print(f"profiler: clip run results {json.dumps(clip_row)}")


async def profiler_encoder_run(c, server):
    """The time in encoders (obs-rust/obs-studio#6046) and outputs (#6057):
    a recording during a run gives the run an encoders list with the
    recording's video and audio encoder, each with calls, under the plugin
    that registered it, and that plugin's row the encode time; and an
    outputs list with the recording output, encoded, with calls."""
    rec_dir = tempfile.mkdtemp(prefix="obs-tier4-profiler-rec-", dir=server.home)
    r = await c.request("SetRecordDirectory", {"recordDirectory": rec_dir})
    check("profiler:record directory set", resp_status(r).get("code") == STATUS_SUCCESS,
          json.dumps(r)[:300])
    code, data = await profiler_vendor(c, "StartSourceProfilerRun", {"seconds": 0})
    check("profiler:an open run for the recording starts",
          code == STATUS_SUCCESS and data.get("started") is True, f"code={code} data={data}")
    r = await c.request("StartRecord")
    check("profiler:recording starts", resp_status(r).get("code") == STATUS_SUCCESS,
          json.dumps(r)[:300])
    # Until both encoders have a row, for at most 15 s: the audio encoder
    # starts when the audio reaches the video.
    encoders, outputs = [], []
    deadline = time.time() + 15
    while time.time() < deadline:
        await asyncio.sleep(0.5)
        code, data = await profiler_vendor(c, "GetSourceProfilerRunResults")
        encoders = data.get("encoders", [])
        outputs = data.get("outputs", [])
        types = {e.get("type") for e in encoders if e.get("encode_calls", 0) > 0}
        recording = any(o.get("type") == "encoded" and o.get("output_calls", 0) > 0 for o in outputs)
        if {"video", "audio"} <= types and recording:
            break
    await c.request("StopRecord", timeout=60.0)
    deadline = time.time() + 30
    while time.time() < deadline:
        r = await c.request("GetRecordStatus")
        if not r.get("d", {}).get("responseData", {}).get("outputActive"):
            break
        await asyncio.sleep(0.25)
    await profiler_vendor(c, "StopSourceProfilerRun")
    keys = ("name", "plugin", "type", "encode_ns", "encode_max_ns", "encode_calls", "removed")
    for kind in ("video", "audio"):
        row = next((e for e in encoders if e.get("type") == kind), {})
        check(f"profiler:the recording's {kind} encoder has its encode time",
              all(k in row for k in keys) and row.get("encode_calls", 0) > 0
              and row.get("encode_ns", 0) > 0 and row.get("plugin") not in (None, "", "core"),
              json.dumps(encoders)[:600])
    video = next((e for e in encoders if e.get("type") == "video"), {})
    plugin = next((p for p in data.get("plugins", []) if p.get("plugin") == video.get("plugin")), {})
    check("profiler:the video encoder's plugin has the encode time",
          plugin.get("encode_calls", 0) > 0, json.dumps(plugin)[:400])
    print(f"profiler: recording run encoders {json.dumps(encoders)}")
    # The recording output (obs-rust/obs-studio#6057): its packets.
    out_keys = ("name", "plugin", "type", "output_ns", "output_max_ns", "output_calls", "removed")
    rec = next((o for o in outputs if o.get("type") == "encoded"), {})
    check("profiler:the recording output has its output time",
          all(k in rec for k in out_keys) and rec.get("output_calls", 0) > 0
          and rec.get("plugin") not in (None, "", "core"),
          json.dumps(outputs)[:600])
    print(f"profiler: recording run outputs {json.dumps(outputs)}")


async def test_source_profiler_vendor(server):
    c, _ = await new_identified_client()
    try:
        for req, data in [
                ("CreateScene", {"sceneName": "T4Profiler"}),
                ("CreateInput", {"sceneName": "T4Profiler",
                                 "inputName": "T4ProfilerColor",
                                 "inputKind": "color_source_v3"}),
                ("SetCurrentProgramScene", {"sceneName": "T4Profiler"})]:
            r = await c.request(req, data)
            check(f"profiler:{req}", resp_status(r).get("code") == STATUS_SUCCESS,
                  json.dumps(r)[:300])

        code, data = await profiler_vendor(c, "GetVirtualCamAudioStatus")
        check("virtualcam:idle A/V status",
              code == STATUS_SUCCESS and isinstance(data.get("configured"), bool)
              and data.get("videoActive") is False
              and isinstance(data.get("audioStatusSupported"), bool)
              and not data.get("audioActive", False),
              f"code={code} data={data}")

        code, data = await profiler_vendor(c, "GetSourceProfilerRunStatus")
        check("profiler:status before a run",
              code == STATUS_SUCCESS and data.get("active") is False
              and data.get("frames") == 0, f"code={code} data={data}")

        code, data = await profiler_vendor(c, "StartSourceProfilerRun",
                                           {"seconds": 1})
        check("profiler:a 1 s run starts",
              code == STATUS_SUCCESS and data.get("started") is True
              and data.get("status", {}).get("active") is True,
              f"code={code} data={data}")

        finished = await wait_profiler_finished(c, timeout=15.0)
        check("profiler:SourceProfilerRunFinished vendor event",
              finished is not None and finished.get("active") is False
              and finished.get("frames", 0) > 0,
              f"event data={finished} events={c.events('VendorEvent')}")

        code, data = await profiler_vendor(c, "GetSourceProfilerRunStatus")
        check("profiler:status after the run",
              code == STATUS_SUCCESS and data.get("active") is False
              and data.get("frames", 0) > 0 and data.get("seconds_left") is None,
              f"code={code} data={data}")

        code, data = await profiler_vendor(c, "GetSourceProfilerRunResults")
        sources = data.get("sources", [])
        check("profiler:results name the color source",
              code == STATUS_SUCCESS and data.get("frames", 0) > 0
              and any(s.get("name") == "T4ProfilerColor"
                      and s.get("plugin") == "image-source" for s in sources),
              f"code={code} data={json.dumps(data)[:600]}")
        check("profiler:a run without GPU timing has no GPU time",
              "gpu_render" not in json.dumps(data), json.dumps(data)[:600])

        # GPU self time (obs-rust/obs-studio#5957): OpenGL and D3D11 have GPU
        # timers, the Metal renderer has none, so its rows have no GPU time.
        seen = len(profiler_finished_events(c))
        code, data = await profiler_vendor(c, "StartSourceProfilerRun",
                                           {"seconds": 1, "gpu": True})
        check("profiler:a 1 s GPU run starts",
              code == STATUS_SUCCESS and data.get("started") is True
              and data.get("status", {}).get("gpu") is True,
              f"code={code} data={data}")
        finished = await wait_profiler_finished(c, timeout=15.0, seen=seen)
        check("profiler:the GPU run finishes", finished is not None,
              f"events={c.events('VendorEvent')}")
        code, data = await profiler_vendor(c, "GetSourceProfilerRunResults")
        color = next((s for s in data.get("sources", [])
                      if s.get("name") == "T4ProfilerColor"), {})
        if sys.platform == "darwin":
            check("profiler:Metal gives no GPU time",
                  code == STATUS_SUCCESS and "gpu_render_avg_ns" not in color,
                  json.dumps(color))
        else:
            avg = color.get("gpu_render_avg_ns")
            peak = color.get("gpu_render_max_ns")
            check("profiler:the color source has GPU time",
                  code == STATUS_SUCCESS and isinstance(avg, int)
                  and isinstance(peak, int) and avg <= peak,
                  json.dumps(data)[:800])
            print(f"profiler: GPU run results {json.dumps(data)}")

        await profiler_queue_run(c, server)
        await profiler_encoder_run(c, server)

        code, data = await profiler_vendor(c, "StartSourceProfilerRun",
                                           {"seconds": -1})
        check("profiler:invalid seconds do not start",
              code == STATUS_SUCCESS and data.get("started") is False
              and "seconds" in data.get("error", ""),
              f"code={code} data={data}")

        code, data = await profiler_vendor(c, "StopSourceProfilerRun")
        check("profiler:stop without a run",
              code == STATUS_SUCCESS
              and data.get("status", {}).get("active") is False,
              f"code={code} data={data}")
    except (TimeoutError, ConnectionError, websockets.ConnectionClosed) as e:
        check("profiler:OBS keeps answering", False,
              f"{type(e).__name__}: {e} (OBS exit code {server.proc.poll()})")
    finally:
        await c.close_conn()


async def run_profiler_phase(obs_bin):
    home = tempfile.mkdtemp(prefix="obs-tier4-")
    server = ObsServer(obs_bin, PORT, password=None, keep_home=home,
                       profile={})
    server.start()
    try:
        print("== source profiler vendor requests ==", flush=True)
        deadline = time.time() + 30
        log = ""
        while time.time() < deadline and PROFILER_LOG not in log:
            await asyncio.sleep(0.25)
            with open(server.log, errors="replace") as f:
                log = f.read()
        check("profiler:vendor registered", PROFILER_LOG in log,
              "the frontend did not register its vendor requests")
        await test_source_profiler_vendor(server)
        if server.proc.poll() is not None:
            server.report_failure()
    except BaseException:
        server.report_failure()
        raise
    finally:
        try:
            server.stop()
        except ProcessLookupError:
            pass  # OBS (and xvfb-run with it) already exited


# Parallel SetVideoSettings (obs-rust/obs-studio#6495). obs-websocket runs
# each request on a thread of its pool, and obs_frontend_reset_video() reset
# the video on the caller's thread: a client that sent two SetVideoSettings
# requests without waiting for the first answer made two threads stop the
# graphics thread and free the mixes at once, so OBS crashed or hung.
VIDEO_RESET_SIZES = [(640 + 32 * i, 360 + 18 * i) for i in range(8)]
VIDEO_RESET_REQUESTS = 48


async def send_video_resets(c, count):
    """SetVideoSettings requests, none waiting for an answer. Every request
    asks for another size than the one before, so each one resets."""
    ids = []
    for i in range(count):
        w, h = VIDEO_RESET_SIZES[i % len(VIDEO_RESET_SIZES)]
        rid = f"video-reset-{i}"
        ids.append(rid)
        await c.send_raw({"op": 6, "d": {
            "requestType": "SetVideoSettings", "requestId": rid,
            "requestData": {"baseWidth": w, "baseHeight": h,
                            "outputWidth": w, "outputHeight": h}}})
    return ids


async def test_parallel_video_resets(server):
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    try:
        await request_when_ready(c, "GetVideoSettings")
        waiting = set(await send_video_resets(c, VIDEO_RESET_REQUESTS))
        codes = []
        deadline = time.time() + 60
        while waiting and time.time() < deadline and c.ws.close_code is None:
            for rid in list(waiting):
                if rid in c._responses:
                    codes.append(resp_status(c._responses.pop(rid)).get("code"))
                    waiting.discard(rid)
            await asyncio.sleep(0.05)
        check("video-reset:every parallel SetVideoSettings is answered",
              not waiting and set(codes) == {STATUS_SUCCESS},
              f"{len(waiting)} of {VIDEO_RESET_REQUESTS} not answered, "
              f"codes={sorted(set(codes))}")
        r = await c.request("GetVideoSettings", timeout=10.0)
        data = r.get("d", {}).get("responseData", {})
        size = (data.get("baseWidth"), data.get("baseHeight"))
        check("video-reset:the video has the size of one of the requests",
              size in VIDEO_RESET_SIZES, f"size={size}")
        check("video-reset:the UI thread still answers",
              await ui_round_trip(c, False), "SetStudioModeEnabled failed")
    except (TimeoutError, ConnectionError, websockets.ConnectionClosed) as e:
        check("video-reset:OBS keeps answering", False,
              f"{type(e).__name__}: {e} (OBS exit code {server.proc.poll()})")
    finally:
        await c.close_conn()
    check("video-reset:OBS still runs", bool(obs_pids(server)),
          f"OBS exit code {server.proc.poll()}")


async def test_quit_during_video_resets(server):
    """SIGTERM with resets under way. The request threads wait for the UI
    thread, and the UI thread waits for them when obs-websocket unloads: OBS
    must quit, not wait for itself."""
    c, _ = await new_identified_client(subscriptions=SUB_NONE)
    await request_when_ready(c, "GetVideoSettings")
    pids = obs_pids(server)
    await send_video_resets(c, VIDEO_RESET_REQUESTS)
    for pid in pids:
        os.kill(pid, signal.SIGTERM)
    # Keep the requests coming until the server goes away, so that some are
    # under way at every step of the shutdown.
    deadline = time.time() + 30
    sent = VIDEO_RESET_REQUESTS
    while time.time() < deadline and obs_pids(server):
        try:
            await send_video_resets(c, 8)
            sent += 8
            await asyncio.sleep(0.002)
        except websockets.ConnectionClosed:
            await asyncio.sleep(0.2)
    print(f"  {sent} requests sent", flush=True)
    left = pids_left_after_sigterm(server)
    await c.close_conn()
    await asyncio.sleep(1)
    with open(server.log, errors="replace") as f:
        log = f.read()
    check("video-reset:OBS quits on SIGTERM during video resets",
          bool(pids) and not left and "Number of memory leaks" in log,
          "still running 30 s after SIGTERM" if left else
          "no clean shutdown in the log")
    # obs_frontend_reset_video() gives up on a blocked UI thread after 10 s:
    # that ends a wait cycle, so a cycle shows only as its warning.
    check("video-reset:no request gave up on the UI thread",
          "not waiting longer" not in log,
          "a request waited for the UI thread until its limit")


async def run_video_reset_phase(obs_bin):
    for title, test in (
            ("parallel video resets", test_parallel_video_resets),
            ("quit during video resets", test_quit_during_video_resets)):
        server = ObsServer(obs_bin, PORT, password=None, profile={})
        server.start()
        try:
            print(f"== {title} ==", flush=True)
            before = len([r for r in RESULTS if not r[1]])
            await test(server)
            if len([r for r in RESULTS if not r[1]]) > before:
                server.report_failure()
        except BaseException:
            server.report_failure()
            raise
        finally:
            try:
                server.stop()
            except ProcessLookupError:
                pass  # OBS (and xvfb-run with it) already exited


async def run_video_reset_only(obs_bin):
    await run_video_reset_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


async def run_profiler_only(obs_bin):
    await run_profiler_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n in failed:
        print(f"  FAIL {n}")
    return 1 if failed else 0


async def run_tbar_only(obs_bin, plugin_dir):
    await run_tbar_phase(obs_bin, plugin_dir)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


async def run_srt_phase(obs_bin):
    """Simple output streaming to an SRT listener (srt:// Custom server)."""
    profile = {
        "Video": {"BaseCX": "640", "BaseCY": "360", "OutputCX": "640",
                  "OutputCY": "360", "FPSType": "0", "FPSCommon": "30"},
        "Output": {"Mode": "Simple"},
        "SimpleOutput": {"StreamEncoder": "x264", "VBitrate": "800"},
    }
    server = ObsServer(obs_bin, PORT, password=None, profile=profile)
    server.start()
    try:
        print("== SRT listener: stop while reconnecting ==", flush=True)
        await test_srt_listener_stop_while_reconnecting()
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()

    wait_for_port_closed(PORT)
    cycles_profile = dict(profile)
    cycles_profile["Output"] = {"Mode": "Simple", "Reconnect": "true",
                                "RetryDelay": "2", "MaxRetries": "20"}
    cycles_profile["SimpleOutput"] = {"StreamEncoder": "x264", "VBitrate": "2500",
                                      "ABitrate": "160", "Preset": "veryfast"}
    server = ObsServer(obs_bin, PORT, password=None, profile=cycles_profile)
    server.start()
    try:
        print("== SRT listener: reconnect cycles ==", flush=True)
        await test_srt_listener_reconnect_cycles(server)
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()

    wait_for_port_closed(PORT)
    server = ObsServer(obs_bin, PORT, password=None, profile=profile)
    server.start()
    try:
        print("== SRT listener: quit while waiting for a caller ==", flush=True)
        await test_srt_listener_quit_while_waiting(server)
    except BaseException:
        server.report_failure()
        raise
    finally:
        server.stop()


async def run_srt_only(obs_bin):
    await run_srt_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    return 1 if failed else 0


async def run_gpu_phase(obs_bin):
    """OBS forced onto llvmpipe: GetStats.gpuAcceleration and the startup
    warning (obs-rust/obs-studio#846, #940); and one libsrt in the
    process."""
    server = ObsServer(obs_bin, PORT, password=None, extra_env={
        "LIBGL_ALWAYS_SOFTWARE": "1", "GALLIUM_DRIVER": "llvmpipe"})
    server.start()
    try:
        print("== packaged libraries ==", flush=True)
        test_one_libsrt_mapped(server)
        print("== GPU acceleration on llvmpipe ==", flush=True)
        await test_gpu_acceleration_software(server.log)
    finally:
        server.stop()


async def run_gpu_only(obs_bin):
    await run_gpu_phase(obs_bin)
    failed = [n for n, ok, _ in RESULTS if not ok]
    print("=" * 60)
    print(f"checks: {len(RESULTS) - len(failed)}/{len(RESULTS)} passed")
    for n, _, detail in (r for r in RESULTS if not r[1]):
        print(f"  - {n}: {detail}")
    # A build without the status provider reports null and skips the
    # state checks; that is not a pass for CI, which builds the provider.
    if not any(n == "stats:gpuAcceleration not green on llvmpipe" for n, _, _ in RESULTS):
        print("gpuAcceleration was null or undocumented: the state was not checked")
        return 1
    return 1 if failed else 0


async def run_all(obs_bin, skip_obs, skip_auth_phase, test_plugin_dir=None):  # noqa: C901
    server_a = server_b = None
    if not skip_obs:
        server_a = ObsServer(obs_bin, PORT, password=None)
        server_a.start()

    try:
        print("== handshake (no auth) ==", flush=True)
        await test_handshake_no_password()
        await test_request_before_identify()
        await test_double_identify()
        await test_bad_rpc_version()
        await test_identify_missing_rpc_version()

        print("== protocol errors ==", flush=True)
        await test_unknown_opcode()
        await test_malformed_json()
        await test_excessive_nesting()
        await test_request_errors()

        print("== events ==", flush=True)
        await test_event_delivery()

        print("== batch ==", flush=True)
        await test_batch()

        print("== request coverage ==", flush=True)
        covered, seen = await test_full_coverage()
    except BaseException:
        if server_a is not None:
            server_a.report_failure()
        raise
    finally:
        if server_a is not None:
            server_a.stop()

    if not (skip_obs and skip_auth_phase):
        if not skip_obs:
            wait_for_port_closed(PORT)
            server_b = ObsServer(obs_bin, PORT, password=PASSWORD)
            server_b.start()
        try:
            print("== handshake (auth required) ==", flush=True)
            await test_auth_handshake()
        finally:
            if server_b is not None:
                server_b.stop()

    if not skip_obs:
        wait_for_port_closed(PORT)
        home_c = tempfile.mkdtemp(prefix="obs-tier4-")
        rec_dir = os.path.join(home_c, "recordings")
        os.makedirs(rec_dir)
        profile = dict(RESCALE_PROFILE)
        profile["AdvOut"] = dict(profile["AdvOut"], RecFilePath=rec_dir)
        server_c = ObsServer(obs_bin, PORT, password=None, keep_home=home_c,
                             profile=profile)
        server_c.start()
        try:
            print("== stats with Rescale Output ==", flush=True)
            await test_stats_rescale_output()
        finally:
            server_c.stop()

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_scripts_phase(obs_bin)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_gpu_phase(obs_bin)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_shutdown_phase(obs_bin)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_live_output_phase(obs_bin)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_srt_phase(obs_bin)

    if not skip_obs and test_plugin_dir:
        wait_for_port_closed(PORT)
        await run_tbar_phase(obs_bin, test_plugin_dir)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_profiler_phase(obs_bin)

    if not skip_obs:
        wait_for_port_closed(PORT)
        await run_video_reset_phase(obs_bin)

    total = len(RESULTS)
    passed = sum(1 for _, ok, _ in RESULTS if ok)
    failed = [n for n, ok, _ in RESULTS if not ok]

    doc = documented_request_types()
    missing = sorted(set(doc) - seen) if doc else []
    print("=" * 60)
    print(f"checks: {passed}/{total} passed")
    print(f"request types exercised: {len(seen)}"
          + (f"/{len(doc)} documented" if doc else ""))
    if missing:
        print("not exercised: " + ", ".join(missing))
    if failed:
        print("failed checks:")
        for n in failed:
            print("  - " + n)
    return 1 if failed else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--obs", default=os.environ.get("OBS_BIN", "obs"),
                    help="obs binary to launch (default: obs on PATH)")
    ap.add_argument("--no-spawn", action="store_true",
                    help="do not launch OBS; connect to an already-running "
                         "server on the port (no-auth for phases A, then the "
                         "auth phase expects a passworded server - used "
                         "mainly for debugging)")
    ap.add_argument("--skip-auth-phase", action="store_true",
                    help="with --no-spawn only: skip the auth-required phase")
    ap.add_argument("--only",
                    choices=["gpu", "shutdown", "scripts", "srt", "tbar",
                             "profiler", "live", "video-reset"],
                    help="run one group: gpu = GetStats.gpuAcceleration and the "
                         "startup warning with OpenGL forced onto llvmpipe; "
                         "shutdown = SIGTERM while recording and during a "
                         "startup dialog; scripts = a Lua script switching "
                         "scenes from a timer; srt = stopping an SRT listener "
                         "and quitting while one waits; tbar = the frontend's "
                         "T-Bar API outside Studio Mode (needs "
                         "--test-plugin-dir); profiler = the source "
                         "profiler's vendor requests; live = RecFormat2 and "
                         "RecQuality changed while OBS runs; "
                         "video-reset = parallel SetVideoSettings requests, "
                         "and SIGTERM while they run")
    ap.add_argument("--test-plugin-dir",
                    default=os.environ.get("TIER4_TEST_PLUGIN_DIR"),
                    help="directory with the test plugins built from "
                         "test/cmocka (the build's test/cmocka directory); "
                         "the phases that need one run only when it is given")
    args = ap.parse_args()
    if args.only == "tbar":
        if not args.test_plugin_dir:
            ap.error("--only tbar needs --test-plugin-dir")
        sys.exit(asyncio.run(run_tbar_only(args.obs, args.test_plugin_dir)))
    if args.only == "profiler":
        sys.exit(asyncio.run(run_profiler_only(args.obs)))
    if args.only == "gpu":
        sys.exit(asyncio.run(run_gpu_only(args.obs)))
    if args.only == "shutdown":
        sys.exit(asyncio.run(run_shutdown_only(args.obs)))
    if args.only == "scripts":
        sys.exit(asyncio.run(run_scripts_only(args.obs)))
    if args.only == "srt":
        sys.exit(asyncio.run(run_srt_only(args.obs)))
    if args.only == "live":
        sys.exit(asyncio.run(run_live_output_only(args.obs)))
    if args.only == "video-reset":
        sys.exit(asyncio.run(run_video_reset_only(args.obs)))
    sys.exit(asyncio.run(
        run_all(args.obs, args.no_spawn, args.skip_auth_phase,
                args.test_plugin_dir)))


if __name__ == "__main__":
    main()
