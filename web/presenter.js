(() => {
  const wsDot = document.getElementById("wsDot");
  const wsStatusText = document.getElementById("wsStatusText");
  const httpsWarning = document.getElementById("httpsWarning");
  const mobileInfoBanner = document.getElementById("mobileInfoBanner");
  const statusAlert = document.getElementById("statusAlert");
  const setupCard = document.getElementById("setupCard");
  const activeCard = document.getElementById("activeCard");
  const activeTitle = document.getElementById("activeTitle");
  const liveStateDot = document.getElementById("liveStateDot");
  const liveStateText = document.getElementById("liveStateText");

  const modeTabs = document.getElementById("modeTabs");
  const nameInput = document.getElementById("nameInput");
  const pinInput = document.getElementById("pinInput");
  const slidesSetup = document.getElementById("slidesSetup");
  const pickPdfBtn = document.getElementById("pickPdfBtn");
  const pickImagesBtn = document.getElementById("pickImagesBtn");
  const pdfFileInput = document.getElementById("pdfFileInput");
  const slideFilesInput = document.getElementById("slideFilesInput");
  const slideFilesStatus = document.getElementById("slideFilesStatus");
  const cameraSetup = document.getElementById("cameraSetup");
  const cameraFacingSelect = document.getElementById("cameraFacingSelect");
  const fileTransferSetup = document.getElementById("fileTransferSetup");
  const pickTransferFilesBtn = document.getElementById("pickTransferFilesBtn");
  const transferFilesInput = document.getElementById("transferFilesInput");
  const transferFilesHint = document.getElementById("transferFilesHint");
  const transferQueueList = document.getElementById("transferQueueList");
  const uploadProgressWrap = document.getElementById("uploadProgressWrap");
  const uploadProgressFill = document.getElementById("uploadProgressFill");
  const uploadProgressText = document.getElementById("uploadProgressText");
  const sentFilesList = document.getElementById("sentFilesList");
  const qualityField = document.getElementById("qualityField");
  const qualitySelect = document.getElementById("qualitySelect");
  const audioRow = document.getElementById("audioRow");
  const audioCheckbox = document.getElementById("audioCheckbox");
  const audioHint = document.getElementById("audioHint");
  const startShareBtn = document.getElementById("startShareBtn");

  const previewBox = document.getElementById("previewBox");
  const localPreview = document.getElementById("localPreview");
  const canvasStageWrap = document.getElementById("canvasStageWrap");
  const stageCanvas = document.getElementById("stageCanvas");
  const stageCtx = stageCanvas.getContext("2d");

  const slideNavBar = document.getElementById("slideNavBar");
  const prevSlideBtn = document.getElementById("prevSlideBtn");
  const slideCounter = document.getElementById("slideCounter");
  const slideJumpSelect = document.getElementById("slideJumpSelect");
  const nextSlideBtn = document.getElementById("nextSlideBtn");
  const addMoreSlidesBtn = document.getElementById("addMoreSlidesBtn");
  const addMoreFilesInput = document.getElementById("addMoreFilesInput");
  const rotateSlideBtn = document.getElementById("rotateSlideBtn");
  const zoomSlideBtn = document.getElementById("zoomSlideBtn");

  const toolLaserBtn = document.getElementById("toolLaserBtn");
  const toolPenBtn = document.getElementById("toolPenBtn");
  const toolUndoBtn = document.getElementById("toolUndoBtn");
  const toolClearBtn = document.getElementById("toolClearBtn");
  const wbBgToggleBtn = document.getElementById("wbBgToggleBtn");
  const swatchBtns = Array.from(document.querySelectorAll(".swatch"));

  const viewerCountVal = document.getElementById("viewerCountVal");
  const durationVal = document.getElementById("durationVal");
  const bitrateVal = document.getElementById("bitrateVal");
  const switchSourceBtn = document.getElementById("switchSourceBtn");
  const flipCameraBtn = document.getElementById("flipCameraBtn");
  const togglePreviewBtn = document.getElementById("togglePreviewBtn");
  const stopShareBtn = document.getElementById("stopShareBtn");

  const QUALITY_PRESETS = {
    presentation: {
      width: 1920,
      height: 1080,
      frameRate: 30,
      maxBitrate: 6_000_000,
      contentHint: "detail",
      degradationPreference: "maintain-resolution",
    },
    balanced: {
      width: 1280,
      height: 720,
      frameRate: 30,
      maxBitrate: 2_500_000,
      contentHint: "detail",
      degradationPreference: "maintain-resolution",
    },
    video: {
      width: 1920,
      height: 1080,
      frameRate: 60,
      maxBitrate: 8_000_000,
      contentHint: "motion",
      degradationPreference: "maintain-framerate",
    },
  };

  let hasDisplayMedia = false;
  let hasGetUserMedia = false;
  let hasCanvasStream = false;

  let activeMode = "screen"; // "screen" | "slides" | "camera" | "whiteboard" | "files"
  let currentFacingMode = "environment";
  let transferFiles = [];
  let sentFiles = [];

  let ws = null;
  let pingTimer = null;
  let durationTimer = null;
  let statsTimer = null;
  let canvasKeepAliveTimer = null;
  let thumbnailTimer = null;
  let thumbInitTimer = null;
  let laserFadeTimer = null;
  let shareStartedAt = 0;
  let localStream = null;
  let isLiveOnStage = false;
  let previewHiddenByUser = false;
  let currentQuality = QUALITY_PRESETS.presentation;
  const peers = new Map(); // receiverId -> RTCPeerConnection
  const prevStats = new Map(); // receiverId -> { bytes, timestamp }
  const thumbCanvas = document.createElement("canvas");
  thumbCanvas.width = 240;
  thumbCanvas.height = 135;
  const thumbCtx = thumbCanvas.getContext("2d");

  // Interactive canvas state
  if (window.pdfjsLib) {
    window.pdfjsLib.GlobalWorkerOptions.workerSrc = "/static/pdf.worker.min.js";
  }

  let slides = [];
  let activePdfDocs = [];
  let slideIndex = 0;
  let zoomLevel = 1;
  let wbDark = true;
  let wbStrokes = [];
  let drawTool = "laser"; // "laser" | "pen"
  let penColor = "#ef4444";
  let laserPos = null; // { x, y, ts } in canvas pixel coords
  let isPointerDown = false;
  let activeStroke = null;

  try {
    const savedName = localStorage.getItem("wallcast_name");
    if (savedName) nameInput.value = savedName;
  } catch {
    // ignore storage restriction
  }

  function showStatus(msg, kind = "info") {
    statusAlert.textContent = msg;
    statusAlert.className = `alert ${kind}`;
    statusAlert.classList.remove("hidden");
  }

  function hideStatus() {
    statusAlert.classList.add("hidden");
  }

  function setBadge(state, text) {
    wsDot.className = `dot ${state}`;
    wsStatusText.textContent = text;
  }

  function setMode(mode) {
    if (mode === "screen" && !hasDisplayMedia) {
      showStatus(
        "Browser HP/tablet tidak mendukung share layar penuh aplikasi lain. Gunakan mode Slide PDF / Gambar, Kamera, atau Papan Tulis.",
        "info"
      );
      return;
    }
    if (mode === "camera" && !hasGetUserMedia) {
      showStatus("Browser ini tidak mengizinkan akses kamera.", "error");
      return;
    }
    if ((mode === "slides" || mode === "whiteboard") && !hasCanvasStream) {
      showStatus("Browser ini tidak mendukung streaming kanvas.", "error");
      return;
    }

    hideStatus();
    activeMode = mode;

    modeTabs.querySelectorAll(".mode-tab").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.mode === mode);
    });

    slidesSetup.classList.toggle("hidden", mode !== "slides");
    cameraSetup.classList.toggle("hidden", mode !== "camera");
    fileTransferSetup.classList.toggle("hidden", mode !== "files");
    qualityField.classList.toggle("hidden", mode === "files");
    audioRow.classList.toggle(
      "hidden",
      mode === "slides" || mode === "whiteboard" || mode === "files"
    );

    if (mode === "camera") {
      audioHint.innerHTML =
        "Centang untuk ikut membagikan suara dari mikrofon HP / tablet.";
      startShareBtn.textContent = "📷 Mulai Share Kamera";
    } else if (mode === "slides") {
      startShareBtn.textContent = "🖼️ Mulai Share Slide";
    } else if (mode === "whiteboard") {
      startShareBtn.textContent = "✏️ Mulai Papan Tulis";
    } else if (mode === "files") {
      startShareBtn.textContent = "📤 Kirim File ke Layar Utama";
    } else {
      audioHint.innerHTML =
        'Saat browser membuka pilihan layar, pastikan opsi <em>"Share tab audio"</em> atau <em>"Share system audio"</em> juga dicentang.';
      startShareBtn.textContent = "🖥️ Mulai Share Screen";
    }
  }

  async function checkCapabilities() {
    if (!window.isSecureContext) {
      let httpsHint = "";
      try {
        const res = await fetch("/api/info");
        if (res.ok) {
          const info = await res.json();
          const host = window.location.hostname || (info.interfaces?.[0]?.ip ?? "127.0.0.1");
          httpsHint = `https://${host}:${info.https_port}`;
        }
      } catch {
        // ignore
      }

      httpsWarning.textContent = "";
      if (httpsHint) {
        httpsWarning.appendChild(
          document.createTextNode(
            "Browser membutuhkan koneksi aman (HTTPS) untuk berbagi layar/kamera. Silakan buka "
          )
        );
        const link = document.createElement("a");
        link.href = httpsHint;
        link.textContent = httpsHint;
        link.style.color = "#fff";
        link.style.fontWeight = "700";
        httpsWarning.appendChild(link);
      } else {
        httpsWarning.textContent =
          "Halaman harus dibuka melalui HTTPS agar fitur berbagi layar dan kamera dapat bekerja.";
      }
      httpsWarning.classList.remove("hidden");
      startShareBtn.disabled = true;
      return false;
    }

    hasDisplayMedia = Boolean(
      navigator.mediaDevices && typeof navigator.mediaDevices.getDisplayMedia === "function"
    );
    hasGetUserMedia = Boolean(
      navigator.mediaDevices && typeof navigator.mediaDevices.getUserMedia === "function"
    );
    hasCanvasStream =
      typeof HTMLCanvasElement !== "undefined" &&
      typeof HTMLCanvasElement.prototype.captureStream === "function";

    const screenTab = modeTabs.querySelector('[data-mode="screen"]');
    if (!hasDisplayMedia && screenTab) {
      screenTab.classList.add("unsupported");
      mobileInfoBanner.innerHTML =
        "<strong>Mode Ponsel / Tablet Aktif:</strong> Browser mobile membatasi perekaman layar penuh aplikasi lain, namun Anda dapat langsung menampilkan <strong>Slide PDF / Gambar</strong>, <strong>Kamera</strong>, atau <strong>Papan Tulis</strong> tanpa install aplikasi apa pun.";
      mobileInfoBanner.classList.remove("hidden");
      setMode("slides");
    }

    return true;
  }

  modeTabs.addEventListener("click", (e) => {
    const btn = e.target.closest(".mode-tab");
    if (!btn) return;
    setMode(btn.dataset.mode);
  });

  function loadImageFile(file) {
    return new Promise((resolve, reject) => {
      const url = URL.createObjectURL(file);
      const img = new Image();
      img.onload = () => {
        URL.revokeObjectURL(url);
        resolve({ kind: "image", img, name: file.name, rotation: 0, strokes: [] });
      };
      img.onerror = () => {
        URL.revokeObjectURL(url);
        reject(new Error(`Gagal membaca gambar ${file.name}`));
      };
      img.src = url;
    });
  }

  function destroyActivePdfDocs() {
    for (const doc of activePdfDocs) {
      try {
        doc.destroy();
      } catch {
        // ignore
      }
    }
    activePdfDocs = [];
  }

  function evictDistantPdfCaches() {
    for (let i = 0; i < slides.length; i++) {
      const s = slides[i];
      if (s.kind === "pdf" && s.cachedCanvas && Math.abs(i - slideIndex) > 1) {
        s.cachedCanvas = null;
        s.cachedW = 0;
        s.cachedH = 0;
      }
    }
  }

  async function ensurePdfSlideRendered(idx) {
    const slide = slides[idx];
    if (!slide || slide.kind !== "pdf") return;

    const targetW = Math.min(Math.max(stageCanvas.width, 1280), 1920);
    const targetH = Math.min(Math.max(stageCanvas.height, 720), 1080);

    if (slide.cachedCanvas && slide.cachedW === targetW && slide.cachedH === targetH) {
      return;
    }
    if (slide.rendering) return;

    slide.rendering = true;
    try {
      const page = await slide.pdfDoc.getPage(slide.pageNum);
      const baseVp = page.getViewport({ scale: 1 });
      const scale = Math.min(targetW / baseVp.width, targetH / baseVp.height);
      const viewport = page.getViewport({ scale });

      const offscreen = document.createElement("canvas");
      offscreen.width = Math.max(1, Math.round(viewport.width));
      offscreen.height = Math.max(1, Math.round(viewport.height));
      const offCtx = offscreen.getContext("2d");
      offCtx.fillStyle = "#ffffff";
      offCtx.fillRect(0, 0, offscreen.width, offscreen.height);

      await page.render({ canvasContext: offCtx, viewport }).promise;
      slide.cachedCanvas = offscreen;
      slide.cachedW = targetW;
      slide.cachedH = targetH;
      evictDistantPdfCaches();
      if (idx === slideIndex) {
        renderCanvas();
        if (idx + 1 < slides.length) {
          ensurePdfSlideRendered(idx + 1);
        }
      }
    } catch (err) {
      console.error("Failed to render PDF slide:", err);
    } finally {
      slide.rendering = false;
    }
  }

  function rebuildSlideJumpSelect() {
    slideJumpSelect.innerHTML = "";
    slides.forEach((s, i) => {
      const opt = document.createElement("option");
      opt.value = String(i);
      const label = s.kind === "pdf" ? `Hal ${s.pageNum}` : s.name;
      opt.textContent = `${i + 1}. ${label.slice(0, 26)}`;
      if (i === slideIndex) opt.selected = true;
      slideJumpSelect.appendChild(opt);
    });
    slideJumpSelect.classList.toggle("hidden", slides.length <= 1);
  }

  async function loadPdfFile(file, replaceExisting) {
    if (!window.pdfjsLib) {
      showStatus("Modul PDF offline belum termuat. Muat ulang halaman.", "error");
      return false;
    }

    slideFilesStatus.textContent = `Memuat PDF ${file.name}...`;
    try {
      const data = new Uint8Array(await file.arrayBuffer());
      const pdfDoc = await window.pdfjsLib.getDocument({
        data,
        isEvalSupported: false,
      }).promise;
      const newSlides = [];
      for (let pageNum = 1; pageNum <= pdfDoc.numPages; pageNum++) {
        newSlides.push({
          kind: "pdf",
          pdfDoc,
          pageNum,
          name: `${file.name} (${pageNum})`,
          rotation: 0,
          strokes: [],
          cachedCanvas: null,
          cachedW: 0,
          cachedH: 0,
          rendering: false,
        });
      }

      if (replaceExisting) {
        destroyActivePdfDocs();
        slides = newSlides;
        slideIndex = 0;
      } else {
        const startIdx = slides.length;
        slides = slides.concat(newSlides);
        slideIndex = startIdx;
      }
      activePdfDocs.push(pdfDoc);
      zoomLevel = 1;
      slideFilesStatus.textContent = `PDF siap: ${file.name} (${pdfDoc.numPages} slide).`;
      rebuildSlideJumpSelect();
      updateSlideControls();
      await ensurePdfSlideRendered(slideIndex);
      renderCanvas();
      return true;
    } catch (err) {
      console.error("PDF load error:", err);
      showStatus(
        `Gagal membuka PDF ${file.name}: ${err?.message || "pastikan file PDF tidak terkunci password."}`,
        "error"
      );
      slideFilesStatus.textContent = "Gagal memuat PDF. Pilih file PDF lain atau gambar.";
      return false;
    }
  }

  async function handleMixedSlideFiles(fileList, replaceExisting) {
    const files = Array.from(fileList || []);
    if (files.length === 0) return;

    const hasPpt = files.some((f) => /\.(ppt|pptx)$/i.test(f.name));
    if (hasPpt) {
      showStatus(
        "File PowerPoint (.ppt/.pptx) perlu diekspor/simpan ke PDF terlebih dahulu di HP agar font & tata letak tampil 100% rapi.",
        "info"
      );
    }

    const pdfFiles = files.filter(
      (f) => f.type === "application/pdf" || /\.pdf$/i.test(f.name)
    );
    const imageFiles = files.filter((f) => f.type.startsWith("image/"));

    let replaced = !replaceExisting;
    for (const pdf of pdfFiles) {
      await loadPdfFile(pdf, !replaced);
      replaced = true;
    }

    if (imageFiles.length > 0) {
      const loaded = [];
      for (const file of imageFiles) {
        try {
          loaded.push(await loadImageFile(file));
        } catch (err) {
          console.warn(err);
        }
      }
      if (loaded.length > 0) {
        if (!replaced) {
          destroyActivePdfDocs();
          slides = loaded;
          slideIndex = 0;
        } else {
          const startIdx = slides.length;
          slides = slides.concat(loaded);
          if (pdfFiles.length === 0) slideIndex = startIdx;
        }
        zoomLevel = 1;
        slideFilesStatus.textContent = `${slides.length} slide siap ditampilkan.`;
        rebuildSlideJumpSelect();
        updateSlideControls();
        renderCanvas();
      } else if (pdfFiles.length === 0) {
        showStatus("File gambar tidak dapat dimuat. Pilih format PDF, JPG, PNG, atau WebP.", "error");
      }
    }
  }

  pickPdfBtn.addEventListener("click", () => {
    pdfFileInput.value = "";
    pdfFileInput.click();
  });

  pickImagesBtn.addEventListener("click", () => {
    slideFilesInput.value = "";
    slideFilesInput.click();
  });

  pdfFileInput.addEventListener("change", () => {
    handleMixedSlideFiles(pdfFileInput.files, true);
  });

  slideFilesInput.addEventListener("change", () => {
    handleMixedSlideFiles(slideFilesInput.files, true);
  });

  addMoreFilesInput.addEventListener("change", () => {
    handleMixedSlideFiles(addMoreFilesInput.files, false);
    addMoreFilesInput.value = "";
  });

  function formatFileSize(bytes) {
    if (!Number.isFinite(bytes) || bytes < 1024) return `${bytes || 0} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function renderTransferQueue() {
    transferQueueList.innerHTML = "";
    transferQueueList.classList.toggle("hidden", transferFiles.length === 0);
    if (transferFiles.length === 0) {
      transferFilesHint.textContent =
        "Pilih file apa saja (.pptx, .pdf, .docx, .xlsx, video, gambar, .zip — maks. 100 MB per kiriman; file program/skrip/makro diblokir demi keamanan).";
      return;
    }

    const totalBytes = transferFiles.reduce((acc, f) => acc + (f.size || 0), 0);
    transferFilesHint.textContent = `${transferFiles.length} file dipilih (${formatFileSize(totalBytes)}).`;
    transferFiles.forEach((file) => {
      const row = document.createElement("div");
      row.className = "file-item";
      const meta = document.createElement("div");
      meta.className = "file-meta";
      const nm = document.createElement("div");
      nm.className = "file-name";
      nm.textContent = file.name;
      const sub = document.createElement("div");
      sub.className = "file-sub";
      sub.textContent = formatFileSize(file.size);
      meta.appendChild(nm);
      meta.appendChild(sub);
      row.appendChild(meta);
      transferQueueList.appendChild(row);
    });
  }

  function renderSentHistory() {
    sentFilesList.innerHTML = "";
    sentFilesList.classList.toggle("hidden", sentFiles.length === 0);
    sentFiles.forEach((f) => {
      const row = document.createElement("div");
      row.className = "file-item";
      const meta = document.createElement("div");
      meta.className = "file-meta";
      const nm = document.createElement("div");
      nm.className = "file-name";
      nm.textContent = `Terkirim: ${f.saved_name || f.name}`;
      const sub = document.createElement("div");
      sub.className = "file-sub";
      sub.textContent = `${formatFileSize(f.size)}`;
      meta.appendChild(nm);
      meta.appendChild(sub);
      row.appendChild(meta);
      sentFilesList.appendChild(row);
    });
  }

  pickTransferFilesBtn.addEventListener("click", () => {
    transferFilesInput.value = "";
    transferFilesInput.click();
  });

  transferFilesInput.addEventListener("change", () => {
    transferFiles = Array.from(transferFilesInput.files || []);
    renderTransferQueue();
  });

  function uploadSelectedFiles(pin, senderName) {
    return new Promise((resolve) => {
      const formData = new FormData();
      transferFiles.forEach((file) => {
        formData.append("files", file, file.name);
      });

      uploadProgressWrap.classList.remove("hidden");
      uploadProgressFill.style.width = "0%";
      uploadProgressText.textContent = "Mengirim 0%...";

      const xhr = new XMLHttpRequest();
      xhr.open("POST", "/api/files/upload");
      xhr.setRequestHeader("X-WallCast-Pin", pin);
      xhr.setRequestHeader("X-WallCast-Sender", encodeURIComponent(senderName));

      xhr.upload.onprogress = (ev) => {
        if (ev.lengthComputable && ev.total > 0) {
          const pct = Math.min(100, Math.round((ev.loaded / ev.total) * 100));
          uploadProgressFill.style.width = `${pct}%`;
          uploadProgressText.textContent = `Mengirim ${pct}% (${formatFileSize(ev.loaded)} / ${formatFileSize(ev.total)})`;
        }
      };

      xhr.onload = () => {
        uploadProgressWrap.classList.add("hidden");
        startShareBtn.disabled = false;
        let payload = {};
        try {
          payload = JSON.parse(xhr.responseText || "{}");
        } catch {
          // ignore
        }

        if (xhr.status >= 200 && xhr.status < 300) {
          const uploaded = Array.isArray(payload.uploaded) ? payload.uploaded : [];
          sentFiles = uploaded.concat(sentFiles).slice(0, 10);
          renderSentHistory();
          transferFiles = [];
          transferFilesInput.value = "";
          renderTransferQueue();
          showStatus(
            `${uploaded.length} file berhasil dikirim ke PC Command Center.`,
            "success"
          );
        } else {
          showStatus(payload.error || `Gagal mengirim file (HTTP ${xhr.status}).`, "error");
          if (xhr.status === 403) {
            pinInput.focus();
            pinInput.select();
          }
        }
        resolve();
      };

      xhr.onerror = () => {
        uploadProgressWrap.classList.add("hidden");
        startShareBtn.disabled = false;
        showStatus("Koneksi terputus saat mengirim file.", "error");
        resolve();
      };

      xhr.send(formData);
    });
  }

  function currentStrokeList() {
    if (activeMode === "whiteboard") return wbStrokes;
    return slides[slideIndex] ? slides[slideIndex].strokes : [];
  }

  function updateSlideControls() {
    const total = Math.max(slides.length, 1);
    slideCounter.textContent = `${slides.length ? slideIndex + 1 : 0} / ${total}`;
    if (slideJumpSelect.options.length === slides.length) {
      slideJumpSelect.value = String(slideIndex);
    }
    prevSlideBtn.disabled = slideIndex <= 0;
    nextSlideBtn.disabled = slideIndex >= slides.length - 1;
    zoomSlideBtn.textContent = `🔍 ${zoomLevel}x`;
  }

  function setDrawTool(tool) {
    drawTool = tool;
    toolLaserBtn.classList.toggle("active", tool === "laser");
    toolPenBtn.classList.toggle("active", tool === "pen");
  }

  function updateWbBgButton() {
    wbBgToggleBtn.textContent = wbDark ? "☀️ Terang" : "🌙 Gelap";
  }

  function renderCanvas() {
    const w = stageCanvas.width;
    const h = stageCanvas.height;

    const bgColor = activeMode === "whiteboard" && !wbDark ? "#f8fafc" : "#0b1120";
    stageCtx.fillStyle = bgColor;
    stageCtx.fillRect(0, 0, w, h);

    if (activeMode === "slides" && slides[slideIndex]) {
      const slide = slides[slideIndex];
      const source = slide.kind === "pdf" ? slide.cachedCanvas : slide.img;

      if (source) {
        const srcW = slide.kind === "pdf" ? source.width : source.naturalWidth;
        const srcH = slide.kind === "pdf" ? source.height : source.naturalHeight;
        const rad = (slide.rotation * Math.PI) / 180;
        const rotated = slide.rotation % 180 !== 0;
        const imgW = rotated ? srcH : srcW;
        const imgH = rotated ? srcW : srcH;
        const fitScale = Math.min(w / imgW, h / imgH) * zoomLevel;

        stageCtx.save();
        stageCtx.translate(w / 2, h / 2);
        stageCtx.rotate(rad);
        stageCtx.scale(fitScale, fitScale);
        stageCtx.drawImage(source, -srcW / 2, -srcH / 2);
        stageCtx.restore();
      } else {
        stageCtx.save();
        stageCtx.fillStyle = "rgba(148,163,184,0.75)";
        stageCtx.font = `600 ${Math.round(w * 0.024)}px system-ui, sans-serif`;
        stageCtx.textAlign = "center";
        stageCtx.fillText(`Memuat slide ${slideIndex + 1}...`, w / 2, h / 2);
        stageCtx.restore();
        ensurePdfSlideRendered(slideIndex);
      }
    } else if (activeMode === "whiteboard" && wbStrokes.length === 0) {
      stageCtx.save();
      stageCtx.fillStyle = wbDark ? "rgba(148,163,184,0.45)" : "rgba(71,85,105,0.5)";
      stageCtx.font = `600 ${Math.round(w * 0.022)}px system-ui, sans-serif`;
      stageCtx.textAlign = "center";
      stageCtx.fillText("Sentuh atau gambar di sini untuk menampilkan coretan di layar besar", w / 2, h / 2);
      stageCtx.restore();
    }

    // Draw saved strokes
    const strokes = currentStrokeList();
    stageCtx.lineCap = "round";
    stageCtx.lineJoin = "round";
    for (const stroke of strokes) {
      if (!stroke.points || stroke.points.length === 0) continue;
      stageCtx.strokeStyle = stroke.color;
      stageCtx.lineWidth = stroke.width;
      stageCtx.beginPath();
      stageCtx.moveTo(stroke.points[0].x, stroke.points[0].y);
      if (stroke.points.length === 1) {
        stageCtx.lineTo(stroke.points[0].x + 0.1, stroke.points[0].y + 0.1);
      } else {
        for (let i = 1; i < stroke.points.length; i++) {
          stageCtx.lineTo(stroke.points[i].x, stroke.points[i].y);
        }
      }
      stageCtx.stroke();
    }

    // Draw laser pointer
    if (laserPos && Date.now() - laserPos.ts < 1200) {
      const r = Math.max(12, w * 0.013);
      const grad = stageCtx.createRadialGradient(laserPos.x, laserPos.y, 1, laserPos.x, laserPos.y, r * 1.9);
      grad.addColorStop(0, "rgba(255, 255, 255, 0.98)");
      grad.addColorStop(0.35, "rgba(239, 68, 68, 0.95)");
      grad.addColorStop(1, "rgba(239, 68, 68, 0)");
      stageCtx.fillStyle = grad;
      stageCtx.beginPath();
      stageCtx.arc(laserPos.x, laserPos.y, r * 1.9, 0, Math.PI * 2);
      stageCtx.fill();
    }
  }

  function getCanvasCoords(e) {
    const rect = stageCanvas.getBoundingClientRect();
    const scaleX = stageCanvas.width / (rect.width || 1);
    const scaleY = stageCanvas.height / (rect.height || 1);
    return {
      x: (e.clientX - rect.left) * scaleX,
      y: (e.clientY - rect.top) * scaleY,
    };
  }

  stageCanvas.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    if (stageCanvas.setPointerCapture) {
      try {
        stageCanvas.setPointerCapture(e.pointerId);
      } catch {
        // ignore
      }
    }
    isPointerDown = true;
    const pt = getCanvasCoords(e);

    if (drawTool === "laser") {
      clearTimeout(laserFadeTimer);
      laserPos = { x: pt.x, y: pt.y, ts: Date.now() };
      renderCanvas();
    } else {
      const stroke = {
        color: penColor,
        width: Math.max(4, Math.round(stageCanvas.width * 0.0045)),
        points: [pt],
      };
      currentStrokeList().push(stroke);
      activeStroke = stroke;
      renderCanvas();
    }
  });

  stageCanvas.addEventListener("pointermove", (e) => {
    if (!isPointerDown) return;
    e.preventDefault();
    const pt = getCanvasCoords(e);

    if (drawTool === "laser") {
      laserPos = { x: pt.x, y: pt.y, ts: Date.now() };
      renderCanvas();
    } else if (activeStroke) {
      activeStroke.points.push(pt);
      renderCanvas();
    }
  });

  function finishPointer() {
    if (!isPointerDown) return;
    isPointerDown = false;
    activeStroke = null;
    if (drawTool === "laser" && laserPos) {
      laserPos.ts = Date.now();
      clearTimeout(laserFadeTimer);
      laserFadeTimer = setTimeout(() => {
        laserPos = null;
        renderCanvas();
      }, 1200);
    }
  }

  stageCanvas.addEventListener("pointerup", finishPointer);
  stageCanvas.addEventListener("pointercancel", finishPointer);

  function goToSlide(newIndex) {
    if (newIndex < 0 || newIndex >= slides.length) return;
    slideIndex = newIndex;
    zoomLevel = 1;
    laserPos = null;
    updateSlideControls();
    ensurePdfSlideRendered(slideIndex);
    renderCanvas();
  }

  prevSlideBtn.addEventListener("click", () => {
    goToSlide(slideIndex - 1);
  });

  nextSlideBtn.addEventListener("click", () => {
    goToSlide(slideIndex + 1);
  });

  slideJumpSelect.addEventListener("change", () => {
    const idx = parseInt(slideJumpSelect.value, 10);
    if (!Number.isNaN(idx)) {
      goToSlide(idx);
    }
  });

  addMoreSlidesBtn.addEventListener("click", () => addMoreFilesInput.click());

  rotateSlideBtn.addEventListener("click", () => {
    if (!slides[slideIndex]) return;
    slides[slideIndex].rotation = (slides[slideIndex].rotation + 90) % 360;
    renderCanvas();
  });

  zoomSlideBtn.addEventListener("click", () => {
    zoomLevel = zoomLevel === 1 ? 1.5 : zoomLevel === 1.5 ? 2 : 1;
    updateSlideControls();
    renderCanvas();
  });

  toolLaserBtn.addEventListener("click", () => setDrawTool("laser"));
  toolPenBtn.addEventListener("click", () => setDrawTool("pen"));

  toolUndoBtn.addEventListener("click", () => {
    const list = currentStrokeList();
    if (list.length > 0) {
      list.pop();
      renderCanvas();
    }
  });

  toolClearBtn.addEventListener("click", () => {
    const list = currentStrokeList();
    list.length = 0;
    laserPos = null;
    renderCanvas();
  });

  wbBgToggleBtn.addEventListener("click", () => {
    wbDark = !wbDark;
    updateWbBgButton();
    renderCanvas();
  });

  swatchBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      penColor = btn.dataset.color || "#ef4444";
      swatchBtns.forEach((b) => b.classList.toggle("active", b === btn));
      setDrawTool("pen");
    });
  });

  document.addEventListener("keydown", (e) => {
    if (activeMode !== "slides" || activeCard.classList.contains("hidden")) return;
    if (e.key === "ArrowLeft") prevSlideBtn.click();
    if (e.key === "ArrowRight") nextSlideBtn.click();
  });

  async function captureScreen(preset, wantAudio) {
    const videoConstraints = {
      width: { ideal: preset.width },
      height: { ideal: preset.height },
      frameRate: { ideal: preset.frameRate, max: preset.frameRate },
    };

    try {
      const stream = await navigator.mediaDevices.getDisplayMedia({
        video: videoConstraints,
        audio: wantAudio
          ? {
              echoCancellation: false,
              noiseSuppression: false,
              autoGainControl: false,
            }
          : false,
      });
      return { stream, audioFallback: false };
    } catch (err) {
      if (
        wantAudio &&
        (err.name === "NotSupportedError" ||
          err.name === "TypeError" ||
          err.name === "OverconstrainedError")
      ) {
        const stream = await navigator.mediaDevices.getDisplayMedia({
          video: videoConstraints,
          audio: false,
        });
        return { stream, audioFallback: true };
      }
      throw err;
    }
  }

  async function captureCamera(preset, facingMode, wantAudio) {
    const videoConstraints = {
      facingMode: { ideal: facingMode },
      width: { ideal: preset.width },
      height: { ideal: preset.height },
      frameRate: { ideal: Math.min(preset.frameRate, 30) },
    };
    const audioConstraints = wantAudio
      ? { echoCancellation: true, noiseSuppression: true, autoGainControl: true }
      : false;

    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        video: videoConstraints,
        audio: audioConstraints,
      });
      return { stream, audioFallback: false };
    } catch (err) {
      if (wantAudio) {
        try {
          const stream = await navigator.mediaDevices.getUserMedia({
            video: videoConstraints,
            audio: false,
          });
          return { stream, audioFallback: true };
        } catch {
          // fall through to relaxed video constraint
        }
      }
      const stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode },
        audio: false,
      });
      return { stream, audioFallback: wantAudio };
    }
  }

  function applyTrackHints(stream, preset, bindEnded) {
    const videoTrack = stream.getVideoTracks()[0];
    if (videoTrack) {
      if ("contentHint" in videoTrack) {
        videoTrack.contentHint = preset.contentHint;
      }
      if (bindEnded) {
        videoTrack.onended = () => {
          stopSharing(true);
        };
      }
    }
  }

  async function tuneSenderParameters(pc, preset) {
    const senders = pc.getSenders();
    for (const sender of senders) {
      if (!sender.track || sender.track.kind !== "video") continue;
      try {
        const params = sender.getParameters();
        if (!params.encodings || params.encodings.length === 0) {
          params.encodings = [{}];
        }
        params.encodings[0].maxBitrate = preset.maxBitrate;
        params.encodings[0].maxFramerate = preset.frameRate;
        params.degradationPreference = preset.degradationPreference;
        await sender.setParameters(params);
      } catch (err) {
        console.warn("Could not apply sender parameters:", err);
      }
    }
  }

  function updateViewerCount() {
    const count = peers.size;
    viewerCountVal.textContent = `${count} layar`;
  }

  function formatDuration(ms) {
    const totalSec = Math.floor(ms / 1000);
    const hrs = String(Math.floor(totalSec / 3600)).padStart(2, "0");
    const mins = String(Math.floor((totalSec % 3600) / 60)).padStart(2, "0");
    const secs = String(totalSec % 60).padStart(2, "0");
    return `${hrs}:${mins}:${secs}`;
  }

  function startTimers() {
    clearInterval(durationTimer);
    clearInterval(statsTimer);
    shareStartedAt = Date.now();
    durationVal.textContent = "00:00:00";

    durationTimer = setInterval(() => {
      durationVal.textContent = formatDuration(Date.now() - shareStartedAt);
    }, 1000);

    statsTimer = setInterval(async () => {
      if (!isLiveOnStage) {
        bitrateVal.textContent = "Standby (hemat CPU)";
        return;
      }
      const firstEntry = peers.entries().next().value;
      if (!firstEntry) {
        bitrateVal.textContent = "Menunggu penerima";
        return;
      }
      const [rxId, pc] = firstEntry;
      try {
        const stats = await pc.getStats();
        let bytes = 0;
        let ts = 0;
        let w = 0;
        let h = 0;
        stats.forEach((r) => {
          if (r.type === "outbound-rtp" && r.kind === "video") {
            bytes = r.bytesSent || 0;
            ts = r.timestamp || 0;
            w = r.frameWidth || 0;
            h = r.frameHeight || 0;
          }
        });
        const prev = prevStats.get(rxId);
        let rateLabel = w && h ? `${w}×${h}` : "Aktif";
        if (prev && ts > prev.timestamp) {
          const dt = (ts - prev.timestamp) / 1000;
          const db = bytes - prev.bytes;
          if (dt > 0 && db >= 0) {
            const mbps = ((db * 8) / dt / 1_000_000).toFixed(1);
            rateLabel = `${w ? `${w}×${h} · ` : ""}${mbps} Mbps`;
          }
        }
        prevStats.set(rxId, { bytes, timestamp: ts });
        bitrateVal.textContent = rateLabel;
      } catch {
        // ignore stats error
      }
    }, 3000);
  }

  function sendThumbnailSnapshot() {
    if (!thumbCtx || !ws || ws.readyState !== WebSocket.OPEN || !localStream) return;
    const isCanvasMode = activeMode === "slides" || activeMode === "whiteboard";
    let src = null;
    let srcW = 0;
    let srcH = 0;

    if (isCanvasMode) {
      src = stageCanvas;
      srcW = stageCanvas.width;
      srcH = stageCanvas.height;
    } else if (localPreview.videoWidth > 0 && localPreview.videoHeight > 0) {
      src = localPreview;
      srcW = localPreview.videoWidth;
      srcH = localPreview.videoHeight;
    }

    if (!src || srcW <= 0 || srcH <= 0) return;
    try {
      thumbCtx.fillStyle = "#020617";
      thumbCtx.fillRect(0, 0, thumbCanvas.width, thumbCanvas.height);
      const scale = Math.min(thumbCanvas.width / srcW, thumbCanvas.height / srcH);
      const drawW = srcW * scale;
      const drawH = srcH * scale;
      const dx = (thumbCanvas.width - drawW) / 2;
      const dy = (thumbCanvas.height - drawH) / 2;
      thumbCtx.drawImage(src, dx, dy, drawW, drawH);

      const dataUrl = thumbCanvas.toDataURL("image/jpeg", 0.55);
      if (dataUrl.length <= 32000) {
        ws.send(JSON.stringify({ type: "thumbnail_update", data_url: dataUrl }));
      }
    } catch {
      // ignore snapshot failure
    }
  }

  function startThumbnailLoop() {
    clearTimeout(thumbInitTimer);
    clearInterval(thumbnailTimer);
    thumbInitTimer = setTimeout(sendThumbnailSnapshot, 500);
    thumbnailTimer = setInterval(sendThumbnailSnapshot, 3000);
  }

  function stopTimers() {
    clearInterval(durationTimer);
    clearInterval(statsTimer);
    clearInterval(canvasKeepAliveTimer);
    clearInterval(thumbnailTimer);
    clearTimeout(thumbInitTimer);
    clearTimeout(laserFadeTimer);
    durationTimer = null;
    statsTimer = null;
    canvasKeepAliveTimer = null;
    thumbnailTimer = null;
    thumbInitTimer = null;
    prevStats.clear();
  }

  async function createOfferForReceiver(receiverId) {
    if (!localStream || !ws || ws.readyState !== WebSocket.OPEN) return;

    if (peers.has(receiverId)) {
      peers.get(receiverId).close();
      peers.delete(receiverId);
    }

    const pc = new RTCPeerConnection({ iceServers: [] });
    peers.set(receiverId, pc);
    updateViewerCount();

    localStream.getTracks().forEach((track) => {
      pc.addTrack(track, localStream);
    });
    await tuneSenderParameters(pc, currentQuality);

    pc.onicecandidate = (event) => {
      if (event.candidate && ws && ws.readyState === WebSocket.OPEN) {
        ws.send(JSON.stringify({
          type: "ice_candidate",
          target_id: receiverId,
          candidate: event.candidate,
        }));
      }
    };

    pc.onconnectionstatechange = () => {
      if (pc.connectionState === "failed" || pc.connectionState === "closed") {
        if (peers.get(receiverId) === pc) {
          peers.delete(receiverId);
          updateViewerCount();
        }
      }
    };

    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    ws.send(JSON.stringify({
      type: "offer",
      target_id: receiverId,
      sdp: offer.sdp,
    }));
  }

  function closeAllPeers() {
    for (const pc of peers.values()) {
      pc.onicecandidate = null;
      pc.onconnectionstatechange = null;
      pc.close();
    }
    peers.clear();
    updateViewerCount();
  }

  function cleanupLocalStream() {
    if (localStream) {
      localStream.getTracks().forEach((track) => {
        track.onended = null;
        track.stop();
      });
      localStream = null;
    }
    localPreview.srcObject = null;
  }

  function updateLiveStateUi() {
    if (isLiveOnStage) {
      liveStateDot.className = "dot online";
      liveStateText.textContent = "LIVE — Tampil di Layar";
      setBadge("online", "LIVE");
    } else {
      liveStateDot.className = "dot warn";
      liveStateText.textContent = "STANDBY — Menunggu Dipilih Operator";
      setBadge("warn", "Standby");
      bitrateVal.textContent = "Standby (hemat CPU)";
    }
  }

  function configureActiveUiForMode() {
    const isCanvasMode = activeMode === "slides" || activeMode === "whiteboard";
    previewBox.classList.toggle("hidden", isCanvasMode || previewHiddenByUser);
    canvasStageWrap.classList.toggle("hidden", !isCanvasMode);
    slideNavBar.classList.toggle("hidden", activeMode !== "slides");
    wbBgToggleBtn.classList.toggle("hidden", activeMode !== "whiteboard");
    switchSourceBtn.classList.toggle("hidden", activeMode !== "screen");
    flipCameraBtn.classList.toggle("hidden", activeMode !== "camera");
    togglePreviewBtn.classList.toggle("hidden", isCanvasMode);
    togglePreviewBtn.textContent = previewHiddenByUser
      ? "👁️ Tampilkan Preview"
      : "⚡ Hemat CPU (Sembunyikan Preview)";

    if (activeMode === "slides") {
      activeTitle.textContent = "Presentasi Slide";
    } else if (activeMode === "camera") {
      activeTitle.textContent = "Berbagi Kamera";
    } else if (activeMode === "whiteboard") {
      activeTitle.textContent = "Papan Tulis";
    } else {
      activeTitle.textContent = "Berbagi Layar";
    }
    updateLiveStateUi();
  }

  function stopSharing(notifyServer) {
    isLiveOnStage = false;
    previewHiddenByUser = false;
    stopTimers();
    closeAllPeers();
    cleanupLocalStream();

    if (notifyServer && ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "stop_share" }));
    }
    if (ws) {
      clearInterval(pingTimer);
      ws.onclose = null;
      ws.close();
      ws = null;
    }

    activeCard.classList.add("hidden");
    setupCard.classList.remove("hidden");
    startShareBtn.disabled = false;
    setBadge("warn", "Siap");
  }

  function connectAndJoin(pin, name, hasAudio) {
    if (ws) {
      ws.onclose = null;
      ws.close();
    }

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/ws`);
    ws = socket;
    setBadge("warn", "Menghubungkan...");

    socket.onopen = () => {
      socket.send(JSON.stringify({
        type: "join_presenter",
        pin,
        name,
        has_audio: hasAudio,
      }));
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
        case "auth_error":
          showStatus(msg.message || "PIN salah.", "error");
          stopSharing(false);
          pinInput.focus();
          pinInput.select();
          break;

        case "welcome_presenter":
          isLiveOnStage = Boolean(msg.active);
          setupCard.classList.add("hidden");
          activeCard.classList.remove("hidden");
          configureActiveUiForMode();
          if (activeMode === "screen" || activeMode === "camera") {
            localPreview.srcObject = localStream;
          }
          startTimers();
          startThumbnailLoop();
          if (isLiveOnStage) {
            for (const rxId of msg.receivers || []) {
              await createOfferForReceiver(rxId);
            }
          }
          break;

        case "stream_activate":
          isLiveOnStage = true;
          updateLiveStateUi();
          closeAllPeers();
          for (const rxId of msg.receivers || []) {
            await createOfferForReceiver(rxId);
          }
          break;

        case "stream_deactivate":
          isLiveOnStage = false;
          closeAllPeers();
          updateLiveStateUi();
          break;

        case "receiver_joined":
          if (isLiveOnStage) {
            await createOfferForReceiver(msg.receiver_id);
          }
          break;

        case "receiver_left": {
          const pc = peers.get(msg.receiver_id);
          if (pc) {
            pc.close();
            peers.delete(msg.receiver_id);
            updateViewerCount();
          }
          break;
        }

        case "answer": {
          const pc = peers.get(msg.from_id);
          if (pc && msg.sdp) {
            await pc.setRemoteDescription({ type: "answer", sdp: msg.sdp }).catch((err) => {
              console.error("Failed to set remote answer:", err);
            });
          }
          break;
        }

        case "ice_candidate": {
          const pc = peers.get(msg.from_id);
          if (pc && msg.candidate) {
            await pc.addIceCandidate(msg.candidate).catch((err) => {
              console.warn("ICE error:", err);
            });
          }
          break;
        }

        case "replaced":
          showStatus(`Presentasi Anda digantikan oleh ${msg.by_name || "presenter lain"}.`, "info");
          stopSharing(false);
          break;

        case "kicked":
          showStatus(msg.reason || "Presentasi dihentikan oleh layar penerima.", "error");
          stopSharing(false);
          break;

        case "pong":
          break;
      }
    };

    socket.onclose = () => {
      clearInterval(pingTimer);
      if (localStream) {
        showStatus("Koneksi ke server terputus.", "error");
        stopSharing(false);
      }
    };
  }

  async function handleStartShare() {
    hideStatus();
    const pin = pinInput.value.trim();
    if (!pin) {
      showStatus("Masukkan PIN 6 digit yang tampil di layar penerima.", "error");
      pinInput.focus();
      return;
    }

    if (activeMode === "slides" && slides.length === 0) {
      showStatus("Pilih file slide PDF atau minimal 1 gambar terlebih dahulu.", "error");
      pickPdfBtn.focus();
      return;
    }

    if (activeMode === "files" && transferFiles.length === 0) {
      showStatus("Pilih minimal 1 file untuk dikirim ke PC Command Center.", "error");
      pickTransferFilesBtn.focus();
      return;
    }

    const name = nameInput.value.trim() || "Peserta";
    try {
      localStorage.setItem("wallcast_name", name);
    } catch {
      // ignore
    }

    if (activeMode === "files") {
      startShareBtn.disabled = true;
      await uploadSelectedFiles(pin, name);
      return;
    }

    currentQuality = QUALITY_PRESETS[qualitySelect.value] || QUALITY_PRESETS.presentation;
    const wantAudio = audioCheckbox.checked;

    startShareBtn.disabled = true;
    try {
      if (activeMode === "slides" || activeMode === "whiteboard") {
        stageCanvas.width = currentQuality.width;
        stageCanvas.height = currentQuality.height;
        setDrawTool(activeMode === "whiteboard" ? "pen" : "laser");
        rebuildSlideJumpSelect();
        updateSlideControls();
        updateWbBgButton();
        if (activeMode === "slides") {
          await ensurePdfSlideRendered(slideIndex);
        }
        renderCanvas();
        clearInterval(canvasKeepAliveTimer);
        canvasKeepAliveTimer = setInterval(renderCanvas, 1500);

        localStream = stageCanvas.captureStream(15);
        applyTrackHints(localStream, currentQuality, false);
        connectAndJoin(pin, name, false);
        return;
      }

      if (activeMode === "camera") {
        currentFacingMode = cameraFacingSelect.value || "environment";
        const { stream, audioFallback } = await captureCamera(
          currentQuality,
          currentFacingMode,
          wantAudio
        );
        localStream = stream;
        applyTrackHints(localStream, currentQuality, true);
        if (audioFallback) {
          showStatus("Mikrofon tidak diizinkan; kamera dilanjutkan tanpa audio.", "info");
        }
        connectAndJoin(pin, name, localStream.getAudioTracks().length > 0);
        return;
      }

      // Desktop screen share
      const { stream, audioFallback } = await captureScreen(currentQuality, wantAudio);
      localStream = stream;
      applyTrackHints(localStream, currentQuality, true);

      if (audioFallback) {
        showStatus(
          "Perangkat/tab ini tidak mengizinkan audio; berbagi layar dilanjutkan tanpa audio.",
          "info"
        );
      }

      const hasAudio = localStream.getAudioTracks().length > 0;
      connectAndJoin(pin, name, hasAudio);
    } catch (err) {
      clearInterval(canvasKeepAliveTimer);
      startShareBtn.disabled = false;
      if (err && err.name === "NotAllowedError") {
        showStatus("Izin akses layar/kamera dibatalkan.", "info");
      } else {
        showStatus(`Gagal memulai presentasi: ${err?.message || err}`, "error");
      }
    }
  }

  async function handleSwitchSource() {
    if (!localStream || activeMode !== "screen") return;
    switchSourceBtn.disabled = true;
    try {
      const wantAudio = audioCheckbox.checked;
      const { stream: newStream, audioFallback } = await captureScreen(currentQuality, wantAudio);
      applyTrackHints(newStream, currentQuality, true);

      const oldStream = localStream;
      const oldAudioCount = oldStream.getAudioTracks().length;
      const newVideoTrack = newStream.getVideoTracks()[0];
      const newAudioTrack = newStream.getAudioTracks()[0] || null;
      const newAudioCount = newAudioTrack ? 1 : 0;

      localStream = newStream;
      localPreview.srcObject = newStream;

      const receiverIds = Array.from(peers.keys());
      if (oldAudioCount === newAudioCount) {
        for (const pc of peers.values()) {
          for (const sender of pc.getSenders()) {
            if (sender.track?.kind === "video" && newVideoTrack) {
              await sender.replaceTrack(newVideoTrack);
            } else if (sender.track?.kind === "audio" && newAudioTrack) {
              await sender.replaceTrack(newAudioTrack);
            }
          }
          await tuneSenderParameters(pc, currentQuality);
        }
      } else {
        for (const rxId of receiverIds) {
          await createOfferForReceiver(rxId);
        }
      }

      oldStream.getTracks().forEach((t) => {
        t.onended = null;
        t.stop();
      });

      if (audioFallback) {
        showStatus("Sumber baru tidak memiliki audio; layar diganti tanpa audio.", "info");
      }
    } catch (err) {
      if (err && err.name !== "NotAllowedError") {
        showStatus(`Gagal mengganti layar: ${err?.message || err}`, "error");
      }
    } finally {
      switchSourceBtn.disabled = false;
    }
  }

  async function handleFlipCamera() {
    if (!localStream || activeMode !== "camera") return;
    flipCameraBtn.disabled = true;
    const nextFacing = currentFacingMode === "environment" ? "user" : "environment";
    try {
      const oldVideoTrack = localStream.getVideoTracks()[0];
      if (oldVideoTrack) {
        oldVideoTrack.onended = null;
        oldVideoTrack.stop();
      }

      const { stream: newCamStream } = await captureCamera(currentQuality, nextFacing, false);
      const newVideoTrack = newCamStream.getVideoTracks()[0];
      if (!newVideoTrack) {
        throw new Error("Kamera baru tidak tersedia.");
      }

      currentFacingMode = nextFacing;
      const audioTracks = localStream.getAudioTracks();
      const updatedStream = new MediaStream([newVideoTrack, ...audioTracks]);
      localStream = updatedStream;
      localPreview.srcObject = updatedStream;
      applyTrackHints(updatedStream, currentQuality, true);

      for (const pc of peers.values()) {
        for (const sender of pc.getSenders()) {
          if (sender.track?.kind === "video") {
            await sender.replaceTrack(newVideoTrack);
          }
        }
        await tuneSenderParameters(pc, currentQuality);
      }
    } catch (err) {
      showStatus(`Gagal membalik kamera: ${err?.message || err}`, "error");
    } finally {
      flipCameraBtn.disabled = false;
    }
  }

  startShareBtn.addEventListener("click", handleStartShare);
  switchSourceBtn.addEventListener("click", handleSwitchSource);
  flipCameraBtn.addEventListener("click", handleFlipCamera);
  togglePreviewBtn.addEventListener("click", () => {
    previewHiddenByUser = !previewHiddenByUser;
    const isCanvasMode = activeMode === "slides" || activeMode === "whiteboard";
    previewBox.classList.toggle("hidden", isCanvasMode || previewHiddenByUser);
    togglePreviewBtn.textContent = previewHiddenByUser
      ? "👁️ Tampilkan Preview"
      : "⚡ Hemat CPU (Sembunyikan Preview)";
  });
  stopShareBtn.addEventListener("click", () => stopSharing(true));

  document.addEventListener("visibilitychange", () => {
    if (!localStream || activeMode === "slides" || activeMode === "whiteboard") return;
    if (document.hidden) {
      localPreview.pause();
    } else if (!previewHiddenByUser) {
      localPreview.play().catch(() => {});
    }
  });

  pinInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      handleStartShare();
    }
  });

  window.addEventListener("beforeunload", () => {
    if (ws && ws.readyState === WebSocket.OPEN && localStream) {
      ws.send(JSON.stringify({ type: "stop_share" }));
    }
  });

  checkCapabilities();
  pinInput.focus();
})();
