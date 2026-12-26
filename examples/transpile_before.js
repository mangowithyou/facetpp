// Messy Electron + Three.js open-world & floating AI widget prototype (pre-Gem++)
const { app, BrowserWindow, ipcMain } = require("electron");
const WebSocket = require("ws");
const THREE = require("three");

function createOverlayWindow() {
  const win = new BrowserWindow({
    width: 1280,
    height: 720,
    transparent: true,
    frame: false,
    alwaysOnTop: true,
    webPreferences: { nodeIntegration: true, contextIsolation: false },
  });
  win.setIgnoreMouseEvents(true);
  return win;
}

class CitySimulation {
  constructor() {
    this.scene = new THREE.Scene();
    this.camera = new THREE.PerspectiveCamera(60, 16 / 9, 0.5, 220);
    this.camera.position.set(0, 14, 34);
    this.renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    this.renderer.setSize(1280, 720);
    this.light = new THREE.DirectionalLight(0xffffff, 1.35);
    this.scene.add(this.light);
    this.raycaster = new THREE.Raycaster();
    this.vehicles = [];
    this.buildings = [];
    this.npcs = [];
    this.sparkles = [];
    this.chunkStreamGrid = new Map();
    this.audioContext = new AudioContext();
    this.initEntities();
  }

  initEntities() {
    const vehicleGeom = new THREE.BoxGeometry(1.7, 0.85, 3.0);
    const vehicleMat = new THREE.MeshStandardMaterial({
      color: 0x4da3ff,
      roughness: 0.42,
      metalness: 0.35,
    });
    for (let i = 0; i < 24; i++) {
      const vehicleMesh = new THREE.Mesh(vehicleGeom, vehicleMat);
      vehicleMesh.position.set(-20 + (i % 6) * 8, 0.75, -28 + Math.floor(i / 6) * 7.5);
      this.vehicles.push({ mesh: vehicleMesh, velZ: (i % 2 === 0 ? 1 : -1) * 6.0 });
      this.scene.add(vehicleMesh);
    }

    const towerGeom = new THREE.CylinderGeometry(2.2, 2.5, 14, 8);
    const towerMat = new THREE.MeshStandardMaterial({ roughness: 0.75, metalness: 0.1 });
    for (let j = 0; j < 12; j++) {
      const building = new THREE.Mesh(towerGeom, towerMat);
      const angle = (j / 12) * Math.PI * 2;
      building.position.set(Math.cos(angle) * 28, 7, Math.sin(angle) * 28);
      this.buildings.push(building);
      this.scene.add(building);
    }

    for (let n = 0; n < 16; n++) {
      const npcEntity = { x: -16 + (n % 8) * 4.5, y: 0.9, z: -16 + Math.floor(n / 8) * 4.5 };
      this.npcs.push(npcEntity);
    }

    for (let s = 0; s < 12; s++) {
      this.sparkles.push({ id: s, phase: s * 0.5 });
    }
  }

  async updatePhysicsAndStreaming(dt) {
    for (const v of this.vehicles) {
      v.mesh.position.z += v.velZ * dt;
      if (v.mesh.position.z > 30) v.mesh.position.z = -30;
      if (v.mesh.position.z < -30) v.mesh.position.z = 30;
    }
    // Check collision broadphase and LOD chunk streaming
    this.updateChunkLod(this.camera.position);
    this.raycaster.set(this.camera.position, new THREE.Vector3(0, -0.35, -0.94));
    this.renderer.render(this.scene, this.camera);
  }

  updateChunkLod(pos) {
    const cx = Math.floor(pos.x / 64);
    const cz = Math.floor(pos.z / 64);
    this.chunkStreamGrid.set(`${cx}:${cz}`, { lod: 0, loaded: true });
  }

  inspectVisualFrame() {
    const canvasData = this.renderer.domElement.toDataURL("image/png");
    return { screenshot: canvasData, histogram: null };
  }
}

ipcMain.on("cursor-move", (_evt, payload) => {
  console.log("cursor", payload);
});

const wss = new WebSocket.Server({ port: 8787 });
wss.on("connection", (socket) => {
  socket.on("message", (msg) => console.log("ipc", msg.toString()));
});

app.whenReady().then(() => {
  createOverlayWindow();
  const sim = new CitySimulation();
  setInterval(() => sim.updatePhysicsAndStreaming(1 / 60), 16);
});
