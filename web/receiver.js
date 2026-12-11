(() => {
  const standbyView = document.getElementById("standbyView");
  const stageView = document.getElementById("stageView");
  const wsDot = document.getElementById("wsDot");
  const wsStatusText = document.getElementById("wsStatusText");
  const receiverBanner = document.getElementById("receiverBanner");
  const ifaceSelect = document.getElementById("ifaceSelect");
  const presenterUrlEl = document.getElementById("presenterUrl");
  const copyUrlBtn = document.getElementById("copyUrlBtn");
  const pinDisplay = document.getElementById("pinDisplay");
  const rotatePinBtn = document.getElementById("rotatePinBtn");
  const readyFullscreenBtn = document.getElementById("readyFullscreenBtn");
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
  const kickBtn = document.getElementById("kickBtn");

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
    const url = `https://${ip}:${httpsPort}`;
    presenterUrlEl.textContent = url;
    qrImage.src = `/api/qr?url=${encodeURIComponent(url)}`;
  }

  async function loadServerInfo() {
    try {
      const res = await fetch("/api/info");
      if (!res.ok) return;
      const data = await res.json();
      httpsPort = data.https_port || 8443;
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
    } catch (err) {
      console.error("Failed to fetch /api/info:", err);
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
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ current_pin: currentPin || null }),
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

  kickBtn.addEventListener("click", () => {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "kick_presenter" }));
    }
    teardownStream();
  });

  document.addEventListener("keydown", (e) => {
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
    stageView.classList.remove("hidden");
    showHudTemporarily();
  }

  function exitStage() {
    stageView.classList.add("hidden");
    standbyView.classList.remove("hidden");
    audioUnlockBtn.classList.add("hidden");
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
      if (!pc) return;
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
    }, 1000);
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

  function connectWebSocket() {
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/ws`);
    ws = socket;
    setWsBadge("warn", "Menghubungkan...");

    socket.onopen = () => {
      setWsBadge("online", "Siap Menerima");
      socket.send(JSON.stringify({ type: "join_receiver" }));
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
          currentPin = msg.pin;
          pinDisplay.textContent = msg.pin;
          if (msg.active_presenter) {
            enterStage(msg.active_presenter.name);
          } else {
            teardownStream();
          }
          break;

        case "pin_updated":
          currentPin = msg.pin;
          pinDisplay.textContent = msg.pin;
          break;

        case "presenter_joined":
          enterStage(msg.name);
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
      setWsBadge("error", "Terputus — menyambung ulang...");
      reconnectTimer = setTimeout(connectWebSocket, 2000);
    };

    socket.onerror = () => {
      socket.close();
    };
  }

  loadServerInfo();
  connectWebSocket();
})();
