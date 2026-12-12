(() => {
  const standbyView = document.getElementById("standbyView");
  const remoteViewerGate = document.getElementById("remoteViewerGate");
  const remoteWsDot = document.getElementById("remoteWsDot");
  const remoteWsStatusText = document.getElementById("remoteWsStatusText");
  const remoteViewerAlert = document.getElementById("remoteViewerAlert");
  const remoteDisabledBox = document.getElementById("remoteDisabledBox");
  const refreshViewerStatusBtn = document.getElementById("refreshViewerStatusBtn");
  const remotePinForm = document.getElementById("remotePinForm");
  const viewerPinInput = document.getElementById("viewerPinInput");
  const joinViewerBtn = document.getElementById("joinViewerBtn");
  const remoteWaitingBox = document.getElementById("remoteWaitingBox");
  const remoteQueueText = document.getElementById("remoteQueueText");
  const leaveViewerWaitBtn = document.getElementById("leaveViewerWaitBtn");

  const stageView = document.getElementById("stageView");
  const wsDot = document.getElementById("wsDot");
  const wsStatusText = document.getElementById("wsStatusText");
  const queueSummaryPill = document.getElementById("queueSummaryPill");
  const receiverBanner = document.getElementById("receiverBanner");
  const ifaceSelect = document.getElementById("ifaceSelect");
  const presenterUrlEl = document.getElementById("presenterUrl");
  const copyUrlBtn = document.getElementById("copyUrlBtn");
  const tlsFpDisplay = document.getElementById("tlsFpDisplay");
  const pinDisplay = document.getElementById("pinDisplay");
  const rotatePinBtn = document.getElementById("rotatePinBtn");
  const lockRoomBtn = document.getElementById("lockRoomBtn");
  const moderationBtn = document.getElementById("moderationBtn");
  const remoteViewersBtn = document.getElementById("remoteViewersBtn");
  const readyFullscreenBtn = document.getElementById("readyFullscreenBtn");
  const openControlBtn = document.getElementById("openControlBtn");
  const qrImage = document.getElementById("qrImage");

  const remoteVideo = document.getElementById("remoteVideo");
  const audioUnlockBtn = document.getElementById("audioUnlockBtn");
  const hudBar = document.getElementById("hudBar");
  const hudPresenterName = document.getElementById("hudPresenterName");
  const hudStats = document.getElementById("hudStats");
  const muteBtn = document.getElementById("muteBtn");
  const volumeSlider = document.getElementById("volumeSlider");
  const aspectBtn = document.getElementById("aspectBtn");
  const stageFullscreenBtn = document.getElementById("stageFullscreenBtn");
  const standbyStageBtn = document.getElementById("standbyStageBtn");
  const kickBtn = document.getElementById("kickBtn");
  const leaveViewerStageBtn = document.getElementById("leaveViewerStageBtn");

  let ws = null;
  let pingTimer = null;
  let reconnectTimer = null;
  let peerId = null;
  let activePresenterId = null;
  let pc = null;
  let currentPin = "";
  let httpsPort = 8443;
  let audioUnlocked = false;
  let hudTimer = null;
  let statsTimer = null;
  let prevBytesReceived = 0;
  let prevStatsTimestamp = 0;
  let isLocalClient = false;
  let localToken = "";
  let roomLocked = false;
  let requireApproval = false;
  let allowRemoteViewers = false;
  let remoteViewerCount = 0;
  let certSha256 = "";
  let certShortFp = "";
  let remotePin = "";
  let remoteConnected = false;
  let remoteManualLeave = false;
  let remoteKicked = false;
  let remoteReconnectAttempts = 0;
  let presenters = [];

  function localAdminHeaders(extra = {}) {
    return localToken ? { ...extra, "X-WallCast-Token": localToken } : extra;
  }

  function updateModerationButton() {
    if (!moderationBtn) return;
    if (requireApproval) {
      moderationBtn.textContent = "🛡️ Moderasi: Wajib Pilih (STANDBY)";
      moderationBtn.classList.add("btn-primary");
    } else {
      moderationBtn.textContent = "🛡️ Moderasi: Otomatis";
      moderationBtn.classList.remove("btn-primary");
    }
  }

  function updateRemoteViewersButton() {
    if (!remoteViewersBtn) return;
    if (allowRemoteViewers) {
      remoteViewersBtn.textContent = `👁️ Penonton LAN: Aktif (${remoteViewerCount})`;
      remoteViewersBtn.classList.add("btn-primary");
    } else {
      remoteViewersBtn.textContent = "👁️ Penonton LAN: Nonaktif";
      remoteViewersBtn.classList.remove("btn-primary");
    }
  }

  function updateLocalControlsVisibility() {
    lockRoomBtn.classList.toggle("hidden", !isLocalClient);
    rotatePinBtn.classList.toggle("hidden", !isLocalClient);
    if (moderationBtn) moderationBtn.classList.toggle("hidden", !isLocalClient);
    remoteViewersBtn.classList.toggle("hidden", !isLocalClient);
    openControlBtn.classList.toggle("hidden", !isLocalClient);
    standbyStageBtn.classList.toggle("hidden", !isLocalClient);
    kickBtn.classList.toggle("hidden", !isLocalClient);
    leaveViewerStageBtn.classList.toggle("hidden", isLocalClient);

    if (roomLocked) {
      lockRoomBtn.textContent = "🔓 Sesi Terkunci";
      lockRoomBtn.classList.add("btn-danger");
    } else {
      lockRoomBtn.textContent = "🔒 Kunci Sesi";
      lockRoomBtn.classList.remove("btn-danger");
    }

    updateModerationButton();
    updateRemoteViewersButton();
  }

  function showRemoteAlert(msg, kind = "info") {
    remoteViewerAlert.textContent = msg;
    remoteViewerAlert.className = `alert ${kind}`;
    remoteViewerAlert.classList.remove("hidden");
  }

  function hideRemoteAlert() {
    remoteViewerAlert.classList.add("hidden");
  }

  function setRemoteBadge(state, label) {
    remoteWsDot.className = `dot ${state}`;
    remoteWsStatusText.textContent = label;
  }

  function renderRemoteGate() {
    if (isLocalClient) return;
    remoteDisabledBox.classList.toggle("hidden", allowRemoteViewers || remoteConnected);
    remotePinForm.classList.toggle("hidden", !allowRemoteViewers || remoteConnected);
    remoteWaitingBox.classList.toggle("hidden", !remoteConnected);
  }

  function updateQueueSummary() {
    const label = presenters.length === 0
      ? "0 presenter di antrean"
      : `${presenters.length} presenter siap di antrean`;
    queueSummaryPill.textContent = label;
    if (remoteQueueText) {
      remoteQueueText.textContent = label;
    }
  }

  function selectPresenter(presenterId) {
    if (!isLocalClient || !ws || ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: "select_presenter", presenter_id: presenterId }));
  }

  function kickPresenterById(presenterId) {
    if (!isLocalClient || !ws || ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: "kick_presenter", presenter_id: presenterId }));
  }

  function applyPresentersState(nextList, nextActiveId) {
    const prevActiveId = activePresenterId;
    presenters = Array.isArray(nextList) ? nextList : [];
    activePresenterId = nextActiveId || null;

    if (!activePresenterId) {
      teardownStream();
    } else {
      const activeObj = presenters.find((p) => p.id === activePresenterId);
      if (prevActiveId !== activePresenterId) {
        if (pc) {
          pc.ontrack = null;
          pc.onicecandidate = null;
          pc.onconnectionstatechange = null;
          pc.close();
          pc = null;
        }
        if (remoteVideo.srcObject) {
          remoteVideo.srcObject.getTracks().forEach((t) => t.stop());
          remoteVideo.srcObject = null;
        }
        stopStatsPolling();
        enterStage(activeObj?.name || "Presenter");
      } else if (activeObj) {
        hudPresenterName.textContent = activeObj.name || "Presenter";
      }
    }

    updateQueueSummary();
  }

  function showBanner(msg, kind = "info") {
    receiverBanner.textContent = msg;
    receiverBanner.className = `alert ${kind}`;
    receiverBanner.classList.remove("hidden");
  }

  function hideBanner() {
    receiverBanner.classList.add("hidden");
  }

  function setWsBadge(state, label) {
    wsDot.className = `dot ${state}`;
    wsStatusText.textContent = label;
  }

  function updatePresenterUrl(ip) {
    const baseUrl = `https://${ip}:${httpsPort}`;
    presenterUrlEl.textContent = baseUrl;
    const qrUrl = certSha256 ? `${baseUrl}/#fp=${certSha256}` : baseUrl;
    qrImage.src = `/api/qr?url=${encodeURIComponent(qrUrl)}`;
    if (tlsFpDisplay && certShortFp) {
      tlsFpDisplay.textContent = `Sidik Jari TLS: ${certShortFp}`;
      tlsFpDisplay.title = `SHA-256: ${certSha256}`;
      tlsFpDisplay.classList.remove("hidden");
    }
  }

  async function loadServerInfo() {
    try {
      const res = await fetch("/api/info");
      if (!res.ok) return;
      const data = await res.json();
      isLocalClient = Boolean(data.is_local);
      localToken = data.local_token || "";
      roomLocked = Boolean(data.locked);
      requireApproval = Boolean(data.require_approval);
      allowRemoteViewers = Boolean(data.allow_remote_receivers);
      remoteViewerCount = Number(data.remote_viewer_count) || 0;
      certSha256 = typeof data.cert_sha256 === "string" ? data.cert_sha256 : "";
      certShortFp = typeof data.cert_short_fp === "string" ? data.cert_short_fp : "";
      updateLocalControlsVisibility();
      httpsPort = data.https_port || 8443;

      if (isLocalClient) {
        standbyView.classList.remove("hidden");
        remoteViewerGate.classList.add("hidden");
        const interfaces = Array.isArray(data.interfaces) ? data.interfaces : [];

        if (interfaces.length > 0) {
          ifaceSelect.innerHTML = "";
          interfaces.forEach((iface, idx) => {
            const opt = document.createElement("option");
            opt.value = iface.ip;
            opt.textContent = `${iface.name} (${iface.ip})`;
            if (idx === 0) opt.selected = true;
            ifaceSelect.appendChild(opt);
          });
          if (interfaces.length > 1) {
            ifaceSelect.classList.remove("hidden");
          }
          updatePresenterUrl(interfaces[0].ip);
        } else {
          const host = window.location.hostname || "127.0.0.1";
          updatePresenterUrl(host);
        }
      } else {
        standbyView.classList.add("hidden");
        remoteViewerGate.classList.remove("hidden");
        renderRemoteGate();
      }
    } catch (err) {
      console.error("Failed to fetch /api/info:", err);
      const h = window.location.hostname;
      if (h === "127.0.0.1" || h === "localhost" || h === "::1" || h === "[::1]") {
        isLocalClient = true;
        standbyView.classList.remove("hidden");
        remoteViewerGate.classList.add("hidden");
      } else {
        isLocalClient = false;
        standbyView.classList.add("hidden");
        remoteViewerGate.classList.remove("hidden");
        showRemoteAlert("Gagal terhubung ke server WallCast. Periksa koneksi jaringan.", "error");
        renderRemoteGate();
      }
    }
  }

  ifaceSelect.addEventListener("change", () => {
    if (ifaceSelect.value) {
      updatePresenterUrl(ifaceSelect.value);
    }
  });

  copyUrlBtn.addEventListener("click", async () => {
    const text = presenterUrlEl.textContent.trim();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      const old = copyUrlBtn.textContent;
      copyUrlBtn.textContent = "✅ Tersalin";
      setTimeout(() => (copyUrlBtn.textContent = old), 1600);
    } catch {
      showBanner(`Salin manual alamat ini: ${text}`, "info");
    }
  });

  rotatePinBtn.addEventListener("click", async () => {
    rotatePinBtn.disabled = true;
    try {
      const res = await fetch("/api/pin/rotate", {
        method: "POST",
        headers: localAdminHeaders({ "Content-Type": "application/json" }),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showBanner(err.error || "Gagal mengganti PIN.", "error");
        return;
      }
      const data = await res.json();
      currentPin = data.pin;
      pinDisplay.textContent = data.pin;
      hideBanner();
    } catch {
      showBanner("Tidak dapat terhubung ke server untuk mengganti PIN.", "error");
    } finally {
      rotatePinBtn.disabled = false;
    }
  });

  lockRoomBtn.addEventListener("click", async () => {
    lockRoomBtn.disabled = true;
    try {
      const res = await fetch("/api/room/lock", {
        method: "POST",
        headers: localAdminHeaders({ "Content-Type": "application/json" }),
        body: JSON.stringify({ locked: !roomLocked }),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showBanner(err.error || "Gagal mengubah status kunci sesi.", "error");
        return;
      }
      const data = await res.json();
      roomLocked = Boolean(data.locked);
      updateLocalControlsVisibility();
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengunci sesi.", "error");
    } finally {
      lockRoomBtn.disabled = false;
    }
  });

  if (moderationBtn) {
    moderationBtn.addEventListener("click", async () => {
      moderationBtn.disabled = true;
      try {
        const res = await fetch("/api/room/moderation", {
          method: "POST",
          headers: localAdminHeaders({ "Content-Type": "application/json" }),
          body: JSON.stringify({ require_approval: !requireApproval }),
        });
        if (!res.ok) {
          const err = await res.json().catch(() => ({}));
          showBanner(err.error || "Gagal mengubah mode moderasi.", "error");
          return;
        }
        const data = await res.json();
        requireApproval = Boolean(data.require_approval);
        updateLocalControlsVisibility();
      } catch {
        showBanner("Tidak dapat menghubungi server untuk mengubah mode moderasi.", "error");
      } finally {
        moderationBtn.disabled = false;
      }
    });
  }

  remoteViewersBtn.addEventListener("click", async () => {
    remoteViewersBtn.disabled = true;
    try {
      const res = await fetch("/api/room/remote-viewers", {
        method: "POST",
        headers: localAdminHeaders({ "Content-Type": "application/json" }),
        body: JSON.stringify({ allowed: !allowRemoteViewers }),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showBanner(err.error || "Gagal mengubah mode Penonton LAN.", "error");
        return;
      }
      const data = await res.json();
      allowRemoteViewers = Boolean(data.allowed);
      remoteViewerCount = Number(data.count) || 0;
      updateLocalControlsVisibility();
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengubah mode Penonton LAN.", "error");
    } finally {
      remoteViewersBtn.disabled = false;
    }
  });

  function leaveRemoteViewer(bannerMsg = "", bannerKind = "info") {
    remoteManualLeave = true;
    remoteConnected = false;
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);
    if (ws) {
      ws.onclose = null;
      ws.close();
      ws = null;
    }
    teardownStream();
    if (!isLocalClient) {
      standbyView.classList.add("hidden");
      remoteViewerGate.classList.remove("hidden");
      setRemoteBadge("warn", "Siap");
      if (bannerMsg) {
        showRemoteAlert(bannerMsg, bannerKind);
      } else {
        hideRemoteAlert();
      }
      renderRemoteGate();
    }
  }

  refreshViewerStatusBtn.addEventListener("click", async () => {
    refreshViewerStatusBtn.disabled = true;
    hideRemoteAlert();
    await loadServerInfo();
    refreshViewerStatusBtn.disabled = false;
  });

  joinViewerBtn.addEventListener("click", () => {
    const pin = viewerPinInput.value.trim();
    if (!pin) {
      showRemoteAlert("Masukkan PIN 6 digit yang tampil di layar utama.", "error");
      viewerPinInput.focus();
      return;
    }
    hideRemoteAlert();
    unlockAudio();
    remotePin = pin;
    remoteManualLeave = false;
    remoteKicked = false;
    remoteReconnectAttempts = 0;
    joinViewerBtn.disabled = true;
    connectWebSocket(remotePin);
  });

  viewerPinInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      joinViewerBtn.click();
    }
  });

  leaveViewerWaitBtn.addEventListener("click", () => {
    leaveRemoteViewer();
  });

  leaveViewerStageBtn.addEventListener("click", () => {
    leaveRemoteViewer();
  });

  function unlockAudio() {
    try {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (AudioCtx) {
        const ctx = new AudioCtx();
        if (ctx.state === "suspended") {
          ctx.resume().catch(() => {});
        }
      }
      audioUnlocked = true;
    } catch {
      audioUnlocked = true;
    }
  }

  async function requestFullscreen(el) {
    try {
      if (!document.fullscreenElement && el.requestFullscreen) {
        await el.requestFullscreen();
      }
    } catch {
      // Ignore fullscreen denial
    }
  }

  readyFullscreenBtn.addEventListener("click", async () => {
    unlockAudio();
    await requestFullscreen(document.documentElement);
    readyFullscreenBtn.textContent = "✅ Audio Siap & Layar Penuh Aktif";
    setTimeout(() => {
      readyFullscreenBtn.textContent = "⛶ Layar Penuh & Aktifkan Audio";
    }, 2200);
  });

  function updateMuteButton() {
    if (remoteVideo.muted || remoteVideo.volume === 0) {
      muteBtn.textContent = "🔇 Bisu";
    } else {
      muteBtn.textContent = "🔊 Suara";
    }
  }

  function showHudTemporarily() {
    hudBar.classList.remove("hud-hidden");
    clearTimeout(hudTimer);
    hudTimer = setTimeout(() => {
      if (!stageView.classList.contains("hidden")) {
        hudBar.classList.add("hud-hidden");
      }
    }, 3000);
  }

  stageView.addEventListener("mousemove", showHudTemporarily);
  stageView.addEventListener("click", showHudTemporarily);

  audioUnlockBtn.addEventListener("click", async () => {
    unlockAudio();
    remoteVideo.muted = false;
    try {
      await remoteVideo.play();
    } catch {
      // ignore
    }
    audioUnlockBtn.classList.add("hidden");
    updateMuteButton();
  });

  muteBtn.addEventListener("click", () => {
    remoteVideo.muted = !remoteVideo.muted;
    if (!remoteVideo.muted && remoteVideo.volume === 0) {
      remoteVideo.volume = 1;
      volumeSlider.value = "1";
    }
    audioUnlockBtn.classList.add("hidden");
    updateMuteButton();
  });

  volumeSlider.addEventListener("input", () => {
    const val = parseFloat(volumeSlider.value);
    remoteVideo.volume = val;
    remoteVideo.muted = val === 0;
    updateMuteButton();
  });

  aspectBtn.addEventListener("click", () => {
    const isFill = stageView.classList.toggle("fill");
    aspectBtn.textContent = isFill ? "↔️ Fill" : "↔️ Fit";
  });

  stageFullscreenBtn.addEventListener("click", async () => {
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {});
    } else {
      await requestFullscreen(stageView);
    }
  });

  standbyStageBtn.addEventListener("click", () => {
    selectPresenter(null);
  });

  kickBtn.addEventListener("click", () => {
    kickPresenterById(activePresenterId);
  });

  document.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

    if (isLocalClient && e.key >= "1" && e.key <= "8") {
      const idx = parseInt(e.key, 10) - 1;
      if (presenters[idx]) {
        selectPresenter(presenters[idx].id);
        return;
      }
    }

    if (stageView.classList.contains("hidden")) return;
    if (e.key === "f" || e.key === "F") {
      stageFullscreenBtn.click();
    } else if (e.key === "m" || e.key === "M") {
      muteBtn.click();
    }
  });

  function enterStage(name) {
    hideBanner();
    hudPresenterName.textContent = name || "Presenter";
    hudStats.textContent = "Menghubungkan video...";
    standbyView.classList.add("hidden");
    remoteViewerGate.classList.add("hidden");
    stageView.classList.remove("hidden");
    showHudTemporarily();
  }

  function exitStage() {
    stageView.classList.add("hidden");
    audioUnlockBtn.classList.add("hidden");
    if (isLocalClient) {
      standbyView.classList.remove("hidden");
      remoteViewerGate.classList.add("hidden");
    } else {
      standbyView.classList.add("hidden");
      remoteViewerGate.classList.remove("hidden");
      renderRemoteGate();
    }
  }

  function stopStatsPolling() {
    clearInterval(statsTimer);
    statsTimer = null;
    prevBytesReceived = 0;
    prevStatsTimestamp = 0;
  }

  function startStatsPolling() {
    stopStatsPolling();
    statsTimer = setInterval(async () => {
      if (!pc || hudBar.classList.contains("hud-hidden")) return;
      try {
        const stats = await pc.getStats();
        let width = remoteVideo.videoWidth || 0;
        let height = remoteVideo.videoHeight || 0;
        let fps = 0;
        let bytes = 0;
        let timestamp = 0;

        stats.forEach((report) => {
          if (report.type === "inbound-rtp" && report.kind === "video") {
            if (report.frameWidth) width = report.frameWidth;
            if (report.frameHeight) height = report.frameHeight;
            if (report.framesPerSecond) fps = Math.round(report.framesPerSecond);
            bytes = report.bytesReceived || 0;
            timestamp = report.timestamp || 0;
          }
        });

        let bitrateStr = "";
        if (prevStatsTimestamp > 0 && timestamp > prevStatsTimestamp) {
          const deltaBytes = bytes - prevBytesReceived;
          const deltaSec = (timestamp - prevStatsTimestamp) / 1000;
          if (deltaSec > 0 && deltaBytes >= 0) {
            const mbps = ((deltaBytes * 8) / deltaSec / 1_000_000).toFixed(1);
            bitrateStr = ` · ${mbps} Mbps`;
          }
        }
        prevBytesReceived = bytes;
        prevStatsTimestamp = timestamp;

        if (width > 0 && height > 0) {
          const fpsPart = fps > 0 ? ` · ${fps} fps` : "";
          hudStats.textContent = `${width}×${height}${fpsPart}${bitrateStr}`;
        }
      } catch {
        // ignore stats read error
      }
    }, 3000);
  }

  function teardownStream() {
    stopStatsPolling();
    activePresenterId = null;
    if (pc) {
      pc.ontrack = null;
      pc.onicecandidate = null;
      pc.onconnectionstatechange = null;
      pc.close();
      pc = null;
    }
    if (remoteVideo.srcObject) {
      remoteVideo.srcObject.getTracks().forEach((t) => t.stop());
      remoteVideo.srcObject = null;
    }
    exitStage();
  }

  async function tryAttachAndPlay(stream) {
    remoteVideo.srcObject = stream;
    remoteVideo.muted = false;
    try {
      await remoteVideo.play();
      audioUnlockBtn.classList.add("hidden");
    } catch (err) {
      if (err && err.name === "NotAllowedError") {
        remoteVideo.muted = true;
        await remoteVideo.play().catch(() => {});
        audioUnlockBtn.classList.remove("hidden");
      } else {
        console.warn("Video play warning:", err);
      }
    }
    updateMuteButton();
  }

  function createPeerConnection(presenterId) {
    if (pc) {
      pc.close();
      pc = null;
    }

    const peer = new RTCPeerConnection({ iceServers: [] });
    pc = peer;

    peer.ontrack = (event) => {
      const stream = event.streams && event.streams[0]
        ? event.streams[0]
        : new MediaStream([event.track]);
      tryAttachAndPlay(stream);
    };

    peer.onicecandidate = (event) => {
      if (event.candidate && ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({
          type: "ice_candidate",
          target_id: presenterId,
          candidate: event.candidate,
        }));
      }
    };

    peer.onconnectionstatechange = () => {
      if (!pc || pc !== peer) return;
      const state = peer.connectionState;
      if (state === "connected") {
        startStatsPolling();
      } else if (state === "failed") {
        showBanner("Koneksi P2P gagal. Pastikan laptop dan PC penerima berada di jaringan lokal yang sama (tanpa isolasi AP).", "error");
        teardownStream();
      } else if (state === "closed") {
        stopStatsPolling();
      }
    };

    return peer;
  }

  async function handleOffer(fromId, sdp) {
    activePresenterId = fromId;
    const peer = createPeerConnection(fromId);
    await peer.setRemoteDescription({ type: "offer", sdp });
    const answer = await peer.createAnswer();
    await peer.setLocalDescription(answer);

    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({
        type: "answer",
        target_id: fromId,
        sdp: answer.sdp,
      }));
    }
  }

  function connectWebSocket(pinForRemote = null) {
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);
    if (ws) {
      ws.onclose = null;
      ws.close();
      ws = null;
    }

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/ws`);
    ws = socket;
    if (isLocalClient) {
      setWsBadge("warn", "Menghubungkan...");
    } else {
      setRemoteBadge("warn", "Menghubungkan...");
    }

    socket.onopen = () => {
      if (isLocalClient) {
        setWsBadge("online", "Siap Menerima");
        socket.send(
          JSON.stringify({
            type: "join_receiver",
            local_token: localToken || null,
          })
        );
      } else {
        setRemoteBadge("warn", "Memverifikasi PIN...");
        socket.send(
          JSON.stringify({
            type: "join_receiver",
            pin: pinForRemote || remotePin || "",
          })
        );
      }
      pingTimer = setInterval(() => {
        if (socket.readyState === WebSocket.OPEN) {
          socket.send(JSON.stringify({ type: "ping" }));
        }
      }, 20000);
    };

    socket.onmessage = async (event) => {
      let msg;
      try {
        msg = JSON.parse(event.data);
      } catch {
        return;
      }

      switch (msg.type) {
        case "welcome_receiver":
          peerId = msg.peer_id;
          isLocalClient = Boolean(msg.is_local);
          roomLocked = Boolean(msg.locked);
          requireApproval = Boolean(msg.require_approval);
          allowRemoteViewers = Boolean(msg.allow_remote_receivers);
          remoteViewerCount = Number(msg.remote_viewer_count) || 0;
          updateLocalControlsVisibility();
          if (isLocalClient) {
            if (msg.pin) {
              currentPin = msg.pin;
              pinDisplay.textContent = msg.pin;
            } else {
              pinDisplay.textContent = "------";
            }
          } else {
            remoteConnected = true;
            remoteReconnectAttempts = 0;
            joinViewerBtn.disabled = false;
            hideRemoteAlert();
            setRemoteBadge("online", "Terhubung");
            renderRemoteGate();
          }
          applyPresentersState(msg.presenters || [], msg.active_presenter_id || null);
          break;

        case "presenters_updated":
          applyPresentersState(msg.presenters || [], msg.active_presenter_id || null);
          break;

        case "remote_viewers_updated":
          if (isLocalClient) {
            allowRemoteViewers = Boolean(msg.allowed);
            remoteViewerCount = Number(msg.count) || 0;
            updateLocalControlsVisibility();
          }
          break;

        case "auth_error":
          if (isLocalClient) {
            showBanner(msg.message || "Akses ditolak.", "error");
            setWsBadge("error", "Akses Dibatasi");
          } else {
            remoteConnected = false;
            remoteManualLeave = true;
            joinViewerBtn.disabled = false;
            setRemoteBadge("error", "Ditolak");
            showRemoteAlert(msg.message || "PIN salah atau akses ditolak.", "error");
            if (socket) {
              socket.onclose = null;
              socket.close();
            }
            ws = null;
            renderRemoteGate();
            viewerPinInput.focus();
            viewerPinInput.select();
          }
          break;

        case "kicked":
          if (!isLocalClient) {
            remoteKicked = true;
            remoteConnected = false;
            remotePin = "";
            clearInterval(pingTimer);
            clearTimeout(reconnectTimer);
            if (socket) {
              socket.onclose = null;
              socket.close();
            }
            ws = null;
            teardownStream();
            setRemoteBadge("error", "Dimatikan");
            showRemoteAlert(
              msg.reason || "Mode Penonton LAN dimatikan oleh operator Command Center.",
              "error"
            );
            await loadServerInfo();
          }
          break;

        case "room_lock_updated":
          roomLocked = Boolean(msg.locked);
          updateLocalControlsVisibility();
          break;

        case "moderation_updated":
          if (isLocalClient) {
            requireApproval = Boolean(msg.require_approval);
            updateLocalControlsVisibility();
          }
          break;

        case "pin_updated":
          if (isLocalClient) {
            currentPin = msg.pin;
            pinDisplay.textContent = msg.pin;
          }
          break;

        case "presenter_left":
          if (!activePresenterId || activePresenterId === msg.presenter_id) {
            teardownStream();
          }
          break;

        case "offer":
          await handleOffer(msg.from_id, msg.sdp).catch((err) => {
            console.error("Failed handling offer:", err);
          });
          break;

        case "ice_candidate":
          if (pc && msg.from_id === activePresenterId && msg.candidate) {
            pc.addIceCandidate(msg.candidate).catch((err) => {
              console.warn("ICE candidate error:", err);
            });
          }
          break;

        case "pong":
          break;
      }
    };

    socket.onclose = () => {
      clearInterval(pingTimer);
      if (ws !== socket) return;
      ws = null;

      if (isLocalClient) {
        setWsBadge("error", "Terputus — menyambung ulang...");
        reconnectTimer = setTimeout(() => connectWebSocket(), 2000);
        return;
      }

      if (remoteManualLeave || remoteKicked) {
        joinViewerBtn.disabled = false;
        return;
      }

      if (remoteConnected && remotePin && remoteReconnectAttempts < 5) {
        remoteReconnectAttempts += 1;
        setRemoteBadge("warn", `Menyambung ulang (${remoteReconnectAttempts}/5)...`);
        reconnectTimer = setTimeout(() => connectWebSocket(remotePin), 3000);
      } else {
        remoteConnected = false;
        joinViewerBtn.disabled = false;
        teardownStream();
        setRemoteBadge("error", "Terputus");
        showRemoteAlert("Koneksi ke server terputus.", "error");
        renderRemoteGate();
      }
    };

    socket.onerror = () => {
      socket.close();
    };
  }

  (async () => {
    await loadServerInfo();
    if (isLocalClient) {
      connectWebSocket();
    }
  })();
})();
