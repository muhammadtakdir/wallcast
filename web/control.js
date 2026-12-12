(() => {
  const wsDot = document.getElementById("wsDot");
  const wsStatusText = document.getElementById("wsStatusText");
  const controlBanner = document.getElementById("controlBanner");
  const pinDisplay = document.getElementById("pinDisplay");
  const viewerPinBlock = document.getElementById("viewerPinBlock");
  const viewerPinDisplay = document.getElementById("viewerPinDisplay");
  const ifaceSelect = document.getElementById("ifaceSelect");
  const presenterUrlEl = document.getElementById("presenterUrl");
  const tlsFpBadge = document.getElementById("tlsFpBadge");
  const copyUrlBtn = document.getElementById("copyUrlBtn");
  const rotatePinBtn = document.getElementById("rotatePinBtn");
  const lockRoomBtn = document.getElementById("lockRoomBtn");
  const moderationBtn = document.getElementById("moderationBtn");
  const remoteViewersBtn = document.getElementById("remoteViewersBtn");
  const standbyAllBtn = document.getElementById("standbyAllBtn");

  const presentersCountBadge = document.getElementById("presentersCountBadge");
  const controlPresenterGrid = document.getElementById("controlPresenterGrid");
  const filesCountBadge = document.getElementById("filesCountBadge");
  const openFolderBtn = document.getElementById("openFolderBtn");
  const uploadDirText = document.getElementById("uploadDirText");
  const receivedFilesList = document.getElementById("receivedFilesList");

  let ws = null;
  let pingTimer = null;
  let reconnectTimer = null;
  let httpsPort = 8443;
  let localToken = "";
  let viewerPin = "";
  let roomLocked = false;
  let requireApproval = false;
  let allowRemoteViewers = false;
  let remoteViewerCount = 0;
  let presenters = [];
  let activePresenterId = null;
  let receivedFiles = [];

  function showBanner(msg, kind = "info") {
    controlBanner.textContent = msg;
    controlBanner.className = `alert ${kind}`;
    controlBanner.classList.remove("hidden");
  }

  function hideBanner() {
    controlBanner.classList.add("hidden");
  }

  function setWsBadge(state, label) {
    wsDot.className = `dot ${state}`;
    wsStatusText.textContent = label;
  }

  function localAdminHeaders(extra = {}) {
    return localToken ? { ...extra, "X-WallCast-Token": localToken } : extra;
  }

  function updateLockButton() {
    if (roomLocked) {
      lockRoomBtn.textContent = "🔓 Sesi Terkunci";
      lockRoomBtn.classList.add("btn-danger");
    } else {
      lockRoomBtn.textContent = "🔒 Kunci Sesi";
      lockRoomBtn.classList.remove("btn-danger");
    }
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
    if (viewerPinBlock) {
      viewerPinBlock.classList.toggle("hidden", !allowRemoteViewers);
    }
    if (viewerPinDisplay && viewerPin) {
      viewerPinDisplay.textContent = viewerPin;
    }
  }

  function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes < 1024) return `${bytes || 0} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function formatTime(ms) {
    if (!ms) return "";
    try {
      return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    } catch {
      return "";
    }
  }

  function selectPresenter(presenterId) {
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: "select_presenter", presenter_id: presenterId }));
  }

  function kickPresenterById(presenterId) {
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: "kick_presenter", presenter_id: presenterId }));
  }

  function buildPresenterCard(p, idx) {
    const card = document.createElement("div");
    card.className = `presenter-card${p.id === activePresenterId ? " active" : ""}`;
    card.dataset.presenterId = p.id;
    card.title = `Klik untuk menampilkan ${p.name} ke Layar Utama (tombol ${idx + 1})`;

    const thumbBox = document.createElement("div");
    thumbBox.className = "thumb-box";

    if (p.thumbnail && p.thumbnail.startsWith("data:image/jpeg;base64,")) {
      const img = document.createElement("img");
      img.alt = p.name;
      img.src = p.thumbnail;
      img.dataset.presenterThumb = p.id;
      thumbBox.appendChild(img);
    } else {
      const ph = document.createElement("div");
      ph.className = "thumb-placeholder";
      ph.textContent = "Menunggu preview...";
      ph.dataset.presenterThumb = p.id;
      thumbBox.appendChild(ph);
    }

    const idxBadge = document.createElement("span");
    idxBadge.className = "thumb-index";
    idxBadge.textContent = String(idx + 1);
    thumbBox.appendChild(idxBadge);

    const statusBadge = document.createElement("span");
    statusBadge.className = "thumb-status";
    statusBadge.textContent = p.id === activePresenterId ? "LIVE" : "STANDBY";
    thumbBox.appendChild(statusBadge);

    const xBtn = document.createElement("button");
    xBtn.type = "button";
    xBtn.className = "thumb-kick-btn";
    xBtn.title = `Putuskan ${p.name}`;
    xBtn.textContent = "✕";
    xBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      kickPresenterById(p.id);
    });
    thumbBox.appendChild(xBtn);

    const footer = document.createElement("div");
    footer.className = "thumb-footer";
    const nm = document.createElement("div");
    nm.className = "thumb-name";
    nm.textContent = p.name || "Peserta";
    footer.appendChild(nm);

    card.appendChild(thumbBox);
    card.appendChild(footer);
    card.addEventListener("click", () => selectPresenter(p.id));
    return card;
  }

  function renderPresenters() {
    presentersCountBadge.textContent = `${presenters.length} presenter`;
    standbyAllBtn.disabled = !activePresenterId;

    controlPresenterGrid.innerHTML = "";
    if (presenters.length === 0) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent =
        "Belum ada presenter terhubung. Presenter yang masuk dengan PIN akan muncul di sini beserta preview layarnya.";
      controlPresenterGrid.appendChild(empty);
      return;
    }

    presenters.forEach((p, idx) => {
      controlPresenterGrid.appendChild(buildPresenterCard(p, idx));
    });
  }

  function updatePresenterThumbnailInPlace(presenterId, dataUrl) {
    if (!dataUrl || !dataUrl.startsWith("data:image/jpeg;base64,")) return;
    const target = presenters.find((p) => p.id === presenterId);
    if (target) target.thumbnail = dataUrl;

    document.querySelectorAll("[data-presenter-thumb]").forEach((el) => {
      if (el.dataset.presenterThumb !== presenterId) return;
      if (el.tagName === "IMG") {
        el.src = dataUrl;
      } else {
        const img = document.createElement("img");
        img.alt = target?.name || "Preview";
        img.src = dataUrl;
        img.dataset.presenterThumb = presenterId;
        el.replaceWith(img);
      }
    });
  }

  function renderFilesList() {
    filesCountBadge.textContent = `${receivedFiles.length} file`;
    receivedFilesList.innerHTML = "";

    if (receivedFiles.length === 0) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent =
        'Belum ada file dikirim. Peserta dapat mengirim PPTX, PDF, Word, Excel, gambar, atau video lewat menu "Kirim File".';
      receivedFilesList.appendChild(empty);
      return;
    }

    receivedFiles.forEach((file) => {
      const item = document.createElement("div");
      item.className = "file-item";

      const meta = document.createElement("div");
      meta.className = "file-meta";

      const title = document.createElement("div");
      title.className = "file-name";
      title.textContent = file.saved_name || file.name;

      const sub = document.createElement("div");
      sub.className = "file-sub";
      const timeStr = formatTime(file.uploaded_at_ms);
      sub.textContent = `Dari: ${file.sender || "Peserta"} · ${formatBytes(file.size)}${timeStr ? ` · ${timeStr}` : ""}`;

      meta.appendChild(title);
      meta.appendChild(sub);

      const actions = document.createElement("div");
      actions.className = "file-actions";

      if (file.can_open) {
        const openBtn = document.createElement("button");
        openBtn.type = "button";
        openBtn.className = "btn btn-primary btn-sm";
        openBtn.textContent = "Buka File";
        openBtn.addEventListener("click", async () => {
          openBtn.disabled = true;
          try {
            const res = await fetch(`/api/files/${encodeURIComponent(file.id)}/open`, {
              method: "POST",
              headers: localAdminHeaders(),
            });
            if (!res.ok) {
              const err = await res.json().catch(() => ({}));
              showBanner(err.error || "Gagal membuka file.", "error");
            }
          } catch {
            showBanner("Tidak dapat menghubungi server untuk membuka file.", "error");
          } finally {
            openBtn.disabled = false;
          }
        });
        actions.appendChild(openBtn);
      } else {
        const manualBadge = document.createElement("span");
        manualBadge.className = "hint";
        manualBadge.textContent = "Periksa manual di folder";
        actions.appendChild(manualBadge);
      }

      const dlLink = document.createElement("a");
      dlLink.className = "btn btn-sm";
      dlLink.style.textDecoration = "none";
      dlLink.textContent = "Unduh";
      dlLink.href = `/api/files/${encodeURIComponent(file.id)}/download`;
      actions.appendChild(dlLink);

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "btn btn-danger btn-sm";
      delBtn.textContent = "Hapus";
      delBtn.addEventListener("click", async () => {
        delBtn.disabled = true;
        try {
          const res = await fetch(`/api/files/${encodeURIComponent(file.id)}`, {
            method: "DELETE",
            headers: localAdminHeaders(),
          });
          if (!res.ok) {
            const err = await res.json().catch(() => ({}));
            showBanner(err.error || "Gagal menghapus file.", "error");
          }
        } catch {
          showBanner("Tidak dapat menghubungi server untuk menghapus file.", "error");
        } finally {
          delBtn.disabled = false;
        }
      });
      actions.appendChild(delBtn);

      item.appendChild(meta);
      item.appendChild(actions);
      receivedFilesList.appendChild(item);
    });
  }

  async function loadReceivedFiles() {
    try {
      const res = await fetch("/api/files");
      if (!res.ok) return;
      const data = await res.json();
      if (data.upload_dir) {
        uploadDirText.textContent = `Folder penyimpanan: ${data.upload_dir}`;
      }
      receivedFiles = Array.isArray(data.files) ? data.files : [];
      renderFilesList();
    } catch (err) {
      console.warn("Failed to load received files:", err);
    }
  }

  async function loadServerInfo() {
    try {
      const res = await fetch("/api/info");
      if (!res.ok) return;
      const data = await res.json();
      localToken = data.local_token || "";
      if (data.viewer_pin) {
        viewerPin = data.viewer_pin;
      }
      roomLocked = Boolean(data.locked);
      requireApproval = Boolean(data.require_approval);
      allowRemoteViewers = Boolean(data.allow_remote_receivers);
      remoteViewerCount = Number(data.remote_viewer_count) || 0;
      if (tlsFpBadge && data.cert_short_fp) {
        tlsFpBadge.textContent = `TLS: ${data.cert_short_fp}`;
        tlsFpBadge.title = data.cert_sha256 ? `SHA-256: ${data.cert_sha256}` : "";
        tlsFpBadge.classList.remove("hidden");
      }
      updateLockButton();
      updateModerationButton();
      updateRemoteViewersButton();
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
        presenterUrlEl.textContent = `https://${interfaces[0].ip}:${httpsPort}`;
      } else {
        presenterUrlEl.textContent = `https://${window.location.hostname || "127.0.0.1"}:${httpsPort}`;
      }
    } catch (err) {
      console.error("Failed to fetch /api/info:", err);
    }
  }

  ifaceSelect.addEventListener("change", () => {
    if (ifaceSelect.value) {
      presenterUrlEl.textContent = `https://${ifaceSelect.value}:${httpsPort}`;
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
      pinDisplay.textContent = data.pin;
      if (data.viewer_pin) {
        viewerPin = data.viewer_pin;
        if (viewerPinDisplay) viewerPinDisplay.textContent = data.viewer_pin;
      }
      hideBanner();
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengganti PIN.", "error");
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
      updateLockButton();
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengunci sesi.", "error");
    } finally {
      lockRoomBtn.disabled = false;
    }
  });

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
      updateModerationButton();
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengubah mode moderasi.", "error");
    } finally {
      moderationBtn.disabled = false;
    }
  });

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
      updateRemoteViewersButton();
      if (allowRemoteViewers) {
        showBanner(
          `Mode Penonton LAN aktif. Bagikan PIN Penonton (${viewerPin || "lihat di atas"}) dan tautan ${presenterUrlEl.textContent}/receiver kepada peserta.`,
          "info"
        );
      } else {
        showBanner(
          "Mode Penonton LAN dimatikan. Seluruh penonton jarak jauh telah diputuskan.",
          "info"
        );
      }
    } catch {
      showBanner("Tidak dapat menghubungi server untuk mengubah mode Penonton LAN.", "error");
    } finally {
      remoteViewersBtn.disabled = false;
    }
  });

  standbyAllBtn.addEventListener("click", () => {
    selectPresenter(null);
  });

  openFolderBtn.addEventListener("click", async () => {
    openFolderBtn.disabled = true;
    try {
      const res = await fetch("/api/files/open-folder", {
        method: "POST",
        headers: localAdminHeaders(),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showBanner(err.error || "Gagal membuka folder.", "error");
      }
    } catch {
      showBanner("Tidak dapat membuka folder penyimpanan.", "error");
    } finally {
      openFolderBtn.disabled = false;
    }
  });

  document.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (e.key >= "1" && e.key <= "8") {
      const idx = parseInt(e.key, 10) - 1;
      if (presenters[idx]) {
        selectPresenter(presenters[idx].id);
      }
    }
  });

  function connectWebSocket() {
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/ws`);
    ws = socket;
    setWsBadge("warn", "Menghubungkan...");

    socket.onopen = () => {
      setWsBadge("online", "Operator Aktif");
      socket.send(JSON.stringify({ type: "join_controller", local_token: localToken }));
      pingTimer = setInterval(() => {
        if (socket.readyState === WebSocket.OPEN) {
          socket.send(JSON.stringify({ type: "ping" }));
        }
      }, 20000);
    };

    socket.onmessage = (event) => {
      let msg;
      try {
        msg = JSON.parse(event.data);
      } catch {
        return;
      }

      switch (msg.type) {
        case "welcome_controller":
          pinDisplay.textContent = msg.pin || "------";
          if (msg.viewer_pin) {
            viewerPin = msg.viewer_pin;
          }
          roomLocked = Boolean(msg.locked);
          requireApproval = Boolean(msg.require_approval);
          allowRemoteViewers = Boolean(msg.allow_remote_receivers);
          remoteViewerCount = Number(msg.remote_viewer_count) || 0;
          updateLockButton();
          updateModerationButton();
          updateRemoteViewersButton();
          presenters = Array.isArray(msg.presenters) ? msg.presenters : [];
          activePresenterId = msg.active_presenter_id || null;
          renderPresenters();
          loadReceivedFiles();
          break;

        case "presenters_updated":
          presenters = Array.isArray(msg.presenters) ? msg.presenters : [];
          activePresenterId = msg.active_presenter_id || null;
          renderPresenters();
          break;

        case "presenter_thumbnail":
          updatePresenterThumbnailInPlace(msg.presenter_id, msg.thumbnail);
          break;

        case "pin_updated":
          pinDisplay.textContent = msg.pin;
          if (msg.viewer_pin) {
            viewerPin = msg.viewer_pin;
            if (viewerPinDisplay) viewerPinDisplay.textContent = msg.viewer_pin;
          }
          break;

        case "room_lock_updated":
          roomLocked = Boolean(msg.locked);
          updateLockButton();
          break;

        case "moderation_updated":
          requireApproval = Boolean(msg.require_approval);
          updateModerationButton();
          break;

        case "remote_viewers_updated":
          allowRemoteViewers = Boolean(msg.allowed);
          remoteViewerCount = Number(msg.count) || 0;
          updateRemoteViewersButton();
          break;

        case "file_received":
          if (msg.file) {
            receivedFiles = [
              msg.file,
              ...receivedFiles.filter((f) => f.id !== msg.file.id),
            ];
            renderFilesList();
            showBanner(`File baru masuk dari ${msg.file.sender}: ${msg.file.saved_name}`, "success");
          }
          break;

        case "file_removed":
          receivedFiles = receivedFiles.filter((f) => f.id !== msg.file_id);
          renderFilesList();
          break;

        case "auth_error":
          showBanner(msg.message || "Akses ditolak.", "error");
          setWsBadge("error", "Akses Dibatasi");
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

  (async () => {
    await loadServerInfo();
    connectWebSocket();
  })();
})();
