import * as THREE from "three";
import { VRMLoaderPlugin, VRMUtils } from "@pixiv/three-vrm";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

const FINGER_NAMES = ["Index", "Middle", "Ring", "Little"];
const IDLE_DECK = [
  "breathing",
  "shyWave",
  "curiousTilt",
  "sleepyStretch",
  "happyBounce",
  "playfulPout",
  "thinkingChin"
];

function damp(current, target, lambda, delta) {
  return THREE.MathUtils.lerp(current, target, 1 - Math.exp(-lambda * delta));
}

export class Avatar3D {
  constructor(canvas, options = {}) {
    this.canvas = canvas;
    this.onInteract = typeof options.onInteract === "function" ? options.onInteract : null;
    this.renderer = null;
    this.scene = null;
    this.camera = null;
    this.hemiLight = null;
    this.keyLight = null;
    this.vrm = null;
    this.clock = new THREE.Clock();
    this.elapsed = 0;
    this.frameId = 0;
    this.lastFrame = 0;
    this.fps = 30;
    this.maxFps = 30;
    this.quality = "med";
    this.ecoPaused = false;
    this.darkGlow = false;

    this.amplitude = 0;
    this.targetAmplitude = 0;
    this.musicEnergy = 0;
    this.emotion = "neutral";
    this.gesture = "idle";
    this.intensity = 0;
    this.running = false;
    this.zSign = 1;

    // Tracking
    this.pointerNDC = new THREE.Vector2(0, 0);
    this.lookYaw = 0;
    this.lookPitch = 0;
    this.lastPointerMoveAt = 0;

    // Blink
    this.nextBlinkAt = 2.4;
    this.blinkPhase = 0;
    this.blinkValue = 0;
    this.doubleBlinkQueued = false;

    // Idle animation deck
    this.idlePose = "breathing";
    this.nextIdleSwapAt = 16;

    // Modes & Easter eggs
    this.isDraggingBody = false;
    this.isSitting = false;
    this.chibiMode = false;
    this.currentScale = 1.0;
    this.feetHoverSec = 0;
    this.lastHeadpatCueAt = 0;
    this.lastRaycastAt = 0;
    this.tapTimes = [];

    // Raycaster & arm grab
    this.raycaster = new THREE.Raycaster();
    this.dragArm = null;
    this.dragStart = { x: 0, y: 0 };
    this.armOffset = {
      left: { z: 0, x: 0, elbow: 0 },
      right: { z: 0, x: 0, elbow: 0 }
    };
    this.headpatUntil = 0;
    this.headpatTilt = 0;
    this.flusteredUntil = 0;
    this.nudgeImpulse = { x: 0, y: 0, vx: 0, vy: 0 };
    this.baseBoneRot = new Map();
    this.pickMeshes = [];
  }

  getBone(name) {
    return this.vrm?.humanoid?.getNormalizedBoneNode(name) || null;
  }

  getQualityProfile(quality = this.quality) {
    const nativeDpr = window.devicePixelRatio || 1;
    switch (quality) {
      case "high":
        return { pixelRatio: Math.min(nativeDpr, 1.5), antialias: true, maxFps: 60 };
      case "low":
        return { pixelRatio: 0.85, antialias: false, maxFps: 24 };
      case "lowest":
        return { pixelRatio: 0.65, antialias: false, maxFps: 15 };
      case "med":
      default:
        return { pixelRatio: Math.min(nativeDpr, 1.15), antialias: false, maxFps: 30 };
    }
  }

  setQuality(quality = "med", requestedFps = this.maxFps) {
    const nextQuality = ["high", "med", "low", "lowest"].includes(quality) ? quality : "med";
    const nextMaxFps = Math.min(60, Math.max(10, Number(requestedFps) || 30));
    if (nextQuality === this.quality && nextMaxFps === this.maxFps) return;
    this.quality = nextQuality;
    const profile = this.getQualityProfile(this.quality);
    this.maxFps = nextMaxFps;
    this.fps = this.ecoPaused ? 15 : Math.min(this.maxFps, profile.maxFps);
    if (this.renderer) {
      this.renderer.setPixelRatio(profile.pixelRatio);
      this.renderer.setSize(this.canvas.clientWidth || 380, this.canvas.clientHeight || 420, false);
    }
  }

  setEcoPaused(paused) {
    this.ecoPaused = Boolean(paused);
    const profile = this.getQualityProfile(this.quality);
    this.fps = this.ecoPaused ? 15 : Math.min(this.maxFps, profile.maxFps);
  }

  setDarkGlow(enabled) {
    this.darkGlow = Boolean(enabled);
    if (this.hemiLight) this.hemiLight.intensity = this.darkGlow ? 0.85 : 2.0;
    if (this.keyLight) this.keyLight.intensity = this.darkGlow ? 0.9 : 1.5;
    if (!this.vrm) return;
    this.vrm.scene.traverse((obj) => {
      if (!obj.isMesh || !obj.material) return;
      const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const m of mats) {
        if ("emissiveIntensity" in m) {
          m.emissiveIntensity = this.darkGlow ? 0.55 : 0.0;
        }
      }
    });
  }

  setDragging(dragging) {
    this.isDraggingBody = Boolean(dragging);
    if (this.isDraggingBody) {
      this.nudgeImpulse.vx += (Math.random() < 0.5 ? -1 : 1) * 0.4;
      this.onInteract?.({ zone: "dangle" });
    }
  }

  setSitting(sitting) {
    this.isSitting = Boolean(sitting);
  }

  setMusicEnergy(level) {
    this.musicEnergy = Math.max(0, Math.min(1, Number(level) || 0));
  }

  applyRelaxedPose() {
    if (!this.vrm?.humanoid) return;
    // Live world-Y test: guarantees arms always relax DOWNWARD on both VRM 0.x & 1.0
    this.zSign = 1;
    const testUpper = this.getBone("leftUpperArm");
    const testLower = this.getBone("leftLowerArm");
    if (testUpper && testLower) {
      testUpper.rotation.set(0.08, 0.0, 1.22);
      this.vrm.scene.updateMatrixWorld(true);
      const upperPos = new THREE.Vector3();
      const lowerPos = new THREE.Vector3();
      testUpper.getWorldPosition(upperPos);
      testLower.getWorldPosition(lowerPos);
      if (lowerPos.y > upperPos.y) this.zSign = -1;
    }
    const s = this.zSign;

    const setBone = (name, x, y, z) => {
      const bone = this.getBone(name);
      if (!bone) return;
      bone.rotation.set(x, y, z);
      this.baseBoneRot.set(name, new THREE.Euler(x, y, z));
    };

    setBone("leftUpperArm", 0.08, 0.0, 1.22 * s);
    setBone("rightUpperArm", 0.08, 0.0, -1.22 * s);
    setBone("leftLowerArm", 0.0, -0.25, 0.12 * s);
    setBone("rightLowerArm", 0.0, 0.25, -0.12 * s);
    setBone("leftHand", 0.0, 0.0, 0.08 * s);
    setBone("rightHand", 0.0, 0.0, -0.08 * s);

    for (const side of ["left", "right"]) {
      const curl = side === "left" ? 0.25 * s : -0.25 * s;
      for (const finger of FINGER_NAMES) {
        setBone(`${side}${finger}Proximal`, 0, 0, curl);
        setBone(`${side}${finger}Intermediate`, 0, 0, curl * 0.8);
      }
      setBone(`${side}ThumbProximal`, 0, side === "left" ? -0.18 : 0.18, curl * 0.6);
    }

    for (const name of [
      "hips",
      "spine",
      "chest",
      "neck",
      "head",
      "leftShoulder",
      "rightShoulder",
      "leftUpperLeg",
      "rightUpperLeg",
      "leftLowerLeg",
      "rightLowerLeg"
    ]) {
      const bone = this.getBone(name);
      if (bone) this.baseBoneRot.set(name, bone.rotation.clone());
    }
  }

  async load(base64, fps = 30, quality = this.quality) {
    this.dispose();
    this.quality = ["high", "med", "low", "lowest"].includes(quality) ? quality : "med";
    const profile = this.getQualityProfile(this.quality);
    this.maxFps = Math.min(60, Math.max(10, fps));
    this.fps = Math.min(this.maxFps, profile.maxFps);
    this.renderer = new THREE.WebGLRenderer({
      canvas: this.canvas,
      alpha: true,
      antialias: profile.antialias,
      powerPreference: this.quality === "high" ? "default" : "low-power"
    });
    this.renderer.setPixelRatio(profile.pixelRatio);
    this.renderer.setSize(this.canvas.clientWidth || 380, this.canvas.clientHeight || 420, false);
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.scene = new THREE.Scene();
    const aspect = (this.canvas.clientWidth || 380) / Math.max(1, this.canvas.clientHeight || 420);
    this.camera = new THREE.PerspectiveCamera(28, aspect, 0.1, 20);
    this.camera.position.set(0, 1.25, 3.1);
    this.camera.lookAt(0, 1.15, 0);
    this.hemiLight = new THREE.HemisphereLight(0xffffff, 0x7d9588, this.darkGlow ? 0.85 : 2.0);
    this.scene.add(this.hemiLight);
    this.keyLight = new THREE.DirectionalLight(0xffeadb, this.darkGlow ? 0.9 : 1.5);
    this.keyLight.position.set(-1, 2, 3);
    this.scene.add(this.keyLight);

    const binary = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
    const loader = new GLTFLoader();
    loader.register((parser) => new VRMLoaderPlugin(parser));
    const gltf = await new Promise((resolve, reject) => loader.parse(binary.buffer, "", resolve, reject));
    this.vrm = gltf.userData.vrm;
    if (!this.vrm) throw new Error("The selected file did not contain a VRM avatar.");
    VRMUtils.removeUnnecessaryVertices(gltf.scene);
    VRMUtils.removeUnnecessaryJoints(gltf.scene);
    this.scene.add(this.vrm.scene);
    this.vrm.scene.rotation.y = Math.PI;

    this.pickMeshes = [];
    this.vrm.scene.traverse((obj) => {
      if (obj.isMesh) this.pickMeshes.push(obj);
    });

    this.baseBoneRot.clear();
    this.applyRelaxedPose();
    this.setDarkGlow(this.darkGlow);
    this.vrm.update(0.016);

    this.clock.start();
    this.elapsed = 0;
    this.lastFrame = 0;
    this.running = true;
    this.render(performance.now());
  }

  setEmotion({ emotion = "neutral", gesture = "idle", intensity = 0 }) {
    this.emotion = emotion;
    this.gesture = gesture;
    this.intensity = Math.max(0, Math.min(1, Number(intensity) || 0));
    const expressions = this.vrm?.expressionManager;
    if (!expressions) return;
    const expression = {
      happy: "happy",
      excited: "happy",
      blush: "relaxed",
      calm: "relaxed",
      sad: "sad",
      surprised: "surprised",
      angry: "angry",
      encouraging: "happy"
    }[emotion];
    for (const name of ["happy", "relaxed", "sad", "surprised", "angry"]) {
      expressions.setValue(name, 0);
    }
    if (expression) {
      expressions.setValue(expression, Math.max(0, Math.min(1, this.intensity || 0.55)));
    }
  }

  setAmplitude(value) {
    this.targetAmplitude = Math.max(0, Math.min(1, Number(value) || 0));
    if (this.targetAmplitude < 0.02) this.targetAmplitude = 0;
  }

  updatePointer(clientX, clientY) {
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    this.pointerNDC.x = ((clientX - rect.left) / rect.width) * 2 - 1;
    this.pointerNDC.y = -((clientY - rect.top) / rect.height) * 2 + 1;
    this.lastPointerMoveAt = this.elapsed;

    // Arm drag interaction
    if (this.dragArm) {
      const dx = (clientX - this.dragStart.x) / Math.max(120, rect.width * 0.5);
      const dy = (clientY - this.dragStart.y) / Math.max(120, rect.height * 0.5);
      const s = this.zSign;
      const arm = this.armOffset[this.dragArm];
      if (this.dragArm === "left") {
        arm.z = THREE.MathUtils.clamp(-dx * 1.15 * s, -1.2, 0.45);
        arm.x = THREE.MathUtils.clamp(dy * 0.9, -0.9, 0.75);
        arm.elbow = THREE.MathUtils.clamp(-Math.abs(dx) * 0.55, -0.8, 0.2);
      } else {
        arm.z = THREE.MathUtils.clamp(-dx * 1.15 * s, -0.45, 1.2);
        arm.x = THREE.MathUtils.clamp(dy * 0.9, -0.9, 0.75);
        arm.elbow = THREE.MathUtils.clamp(Math.abs(dx) * 0.55, -0.2, 0.8);
      }
      return;
    }

    // Hovering head = gentle headpat (throttled to ~8 Hz to avoid raycasting every mouse frame)
    const nowMs = performance.now();
    if (!this.ecoPaused && this.vrm && this.camera && this.pickMeshes.length && nowMs - this.lastRaycastAt >= 120) {
      this.lastRaycastAt = nowMs;
      this.raycaster.setFromCamera(this.pointerNDC, this.camera);
      const hits = this.raycaster.intersectObjects(this.pickMeshes, true);
      if (hits.length) {
        const zone = this.classifyHitZone(hits[0].point);
        if (zone === "head") {
          this.headpatUntil = this.elapsed + 1.0;
          this.headpatTilt = this.pointerNDC.x * 0.14;
          if (this.elapsed - this.lastHeadpatCueAt > 6.0) {
            this.lastHeadpatCueAt = this.elapsed;
            this.setEmotion({ emotion: Math.random() < 0.55 ? "happy" : "blush", gesture: "tilt", intensity: 0.75 });
            this.onInteract?.({ zone: "head" });
          }
        }
      }
    }
  }

  classifyHitZone(hitPoint) {
    const distTo = (boneName) => {
      const bone = this.getBone(boneName);
      if (!bone) return Infinity;
      const pos = new THREE.Vector3();
      bone.getWorldPosition(pos);
      return pos.distanceTo(hitPoint);
    };
    const dHead = distTo("head");
    const dLeftHand = Math.min(distTo("leftHand"), distTo("leftLowerArm"));
    const dRightHand = Math.min(distTo("rightHand"), distTo("rightLowerArm"));
    const dFeet = Math.min(distTo("leftFoot"), distTo("rightFoot"));
    const dChest = Math.min(distTo("chest"), distTo("spine"));

    if (dHead < 0.22) return "head";
    if (dFeet < 0.22) return "feet";
    if (dLeftHand < 0.19 && dLeftHand <= dRightHand) return "leftArm";
    if (dRightHand < 0.19) return "rightArm";
    if (dChest < 0.28) return "torso";
    return "body";
  }

  handlePointerDown(clientX, clientY) {
    if (!this.vrm || !this.camera || !this.pickMeshes.length) return false;
    this.updatePointer(clientX, clientY);
    this.raycaster.setFromCamera(this.pointerNDC, this.camera);
    const hits = this.raycaster.intersectObjects(this.pickMeshes, true);
    if (!hits.length) return false;

    const now = performance.now();
    this.tapTimes.push(now);
    this.tapTimes = this.tapTimes.filter((t) => now - t < 2400);
    if (this.tapTimes.length >= 4) {
      this.flusteredUntil = this.elapsed + 2.5;
      this.tapTimes = [];
      this.setEmotion({ emotion: "blush", gesture: "tilt", intensity: 0.9 });
      this.onInteract?.({ zone: "flustered" });
    }

    const zone = this.classifyHitZone(hits[0].point);
    if (zone === "head") {
      this.headpatUntil = this.elapsed + 1.8;
      this.headpatTilt = this.pointerNDC.x * 0.16;
      this.blinkPhase = 1;
      this.setEmotion({ emotion: Math.random() < 0.55 ? "happy" : "blush", gesture: "tilt", intensity: 0.75 });
      this.onInteract?.({ zone: "head" });
      return true;
    }
    if (zone === "leftArm" || zone === "rightArm") {
      this.dragArm = zone === "leftArm" ? "left" : "right";
      this.dragStart = { x: clientX, y: clientY };
      this.onInteract?.({ zone: "arm" });
      return true;
    }
    // Gentle spring-bone impulse on torso / shoulders / twintails
    this.nudgeImpulse.vx += (Math.random() < 0.5 ? -1 : 1) * 0.65;
    this.nudgeImpulse.vy += 0.35;
    this.onInteract?.({ zone: "torso" });
    return false;
  }

  handlePointerUp() {
    this.dragArm = null;
  }

  updateBlink(delta) {
    const em = this.vrm?.expressionManager;
    if (!em) return;
    if (this.elapsed < this.headpatUntil || this.isDraggingBody || this.elapsed < this.flusteredUntil) {
      this.blinkValue = damp(this.blinkValue, this.isDraggingBody ? 0.95 : 0.85, 16, delta);
      em.setValue("blink", this.blinkValue);
      return;
    }
    if (this.blinkPhase === 0 && this.elapsed >= this.nextBlinkAt) this.blinkPhase = 1;
    if (this.blinkPhase === 1) {
      this.blinkValue += delta * 14;
      if (this.blinkValue >= 1) {
        this.blinkValue = 1;
        this.blinkPhase = 2;
      }
    } else if (this.blinkPhase === 2) {
      this.blinkValue -= delta * 7.5;
      if (this.blinkValue <= 0) {
        this.blinkValue = 0;
        this.blinkPhase = 0;
        if (this.doubleBlinkQueued) {
          this.doubleBlinkQueued = false;
          this.nextBlinkAt = this.elapsed + 0.14;
        } else {
          this.doubleBlinkQueued = Math.random() < 0.18;
          this.nextBlinkAt = this.elapsed + (this.doubleBlinkQueued ? 0.18 : 2.6 + Math.random() * 2.4);
        }
      }
    }
    em.setValue("blink", this.blinkValue);
  }

  toggleChibi() {
    this.chibiMode = !this.chibiMode;
    this.onInteract?.({ zone: "chibi", active: this.chibiMode });
    return this.chibiMode;
  }

  updateChibiEasterEgg(delta) {
    if (!this.vrm || !this.camera) return;
    const targetScale = this.chibiMode ? 0.58 : 1.0;
    this.currentScale = damp(this.currentScale, targetScale, 5.5, delta);
    this.vrm.scene.scale.setScalar(this.currentScale);
  }

  updateProceduralPose(delta) {
    const s = this.zSign;
    const t = this.elapsed;

    // Cycle procedural idle deck every 15–35s
    if (!this.ecoPaused && t >= this.nextIdleSwapAt) {
      this.nextIdleSwapAt = t + 15 + Math.random() * 20;
      const idx = Math.floor(Math.random() * IDLE_DECK.length);
      this.idlePose = IDLE_DECK[idx];
    }

    // Damped spring-bone nudge impulse
    this.nudgeImpulse.vx += -this.nudgeImpulse.x * 18 * delta;
    this.nudgeImpulse.vy += -this.nudgeImpulse.y * 18 * delta;
    this.nudgeImpulse.vx *= Math.exp(-6 * delta);
    this.nudgeImpulse.vy *= Math.exp(-6 * delta);
    this.nudgeImpulse.x += this.nudgeImpulse.vx * delta;
    this.nudgeImpulse.y += this.nudgeImpulse.vy * delta;

    // Music bobbing (paused in eco mode)
    const musicBob = !this.ecoPaused ? Math.sin(t * 7.2) * 0.055 * this.musicEnergy : 0;
    const musicSway = !this.ecoPaused ? Math.sin(t * 3.6) * 0.04 * this.musicEnergy : 0;

    // Weight shift on hips + optional sitting pose
    const hips = this.getBone("hips");
    if (hips) {
      const sway = !this.ecoPaused ? Math.sin(t * 0.7) * 0.025 : 0;
      hips.rotation.z = damp(hips.rotation.z, sway + musicSway, 4, delta);
    }
    const sitBend = this.isSitting ? -1.35 : 0;
    const kneeBend = this.isSitting ? 1.45 : 0;
    for (const side of ["left", "right"]) {
      const ul = this.getBone(`${side}UpperLeg`);
      const ll = this.getBone(`${side}LowerLeg`);
      if (ul) ul.rotation.x = damp(ul.rotation.x, sitBend, 5, delta);
      if (ll) ll.rotation.x = damp(ll.rotation.x, kneeBend, 5, delta);
    }

    // Eye + Head (55%) + Neck (25%) + Spine (20%) tracking
    const targetYaw = THREE.MathUtils.clamp(-this.pointerNDC.x * 0.34, -0.34, 0.34);
    const targetPitch = THREE.MathUtils.clamp(-this.pointerNDC.y * 0.2, -0.2, 0.2);
    this.lookYaw = damp(this.lookYaw, targetYaw, 5.5, delta);
    this.lookPitch = damp(this.lookPitch, targetPitch, 5.5, delta);

    const spine = this.getBone("spine");
    if (spine) {
      const base = this.baseBoneRot.get("spine");
      const breath = Math.sin(t * 1.9) * 0.025;
      const stretch = this.idlePose === "sleepyStretch" ? -0.06 : 0;
      spine.rotation.x = damp(spine.rotation.x, (base ? base.x : 0) + breath + stretch + this.lookPitch * 0.2 + this.nudgeImpulse.y * 0.12, 6, delta);
      spine.rotation.y = damp(spine.rotation.y, this.lookYaw * 0.2, 5, delta);
      spine.rotation.z = damp(spine.rotation.z, (base ? base.z : 0) + this.nudgeImpulse.x * 0.1 + musicSway * 0.5, 6, delta);
    }

    const idleTilt =
      this.idlePose === "curiousTilt"
        ? 0.09
        : this.idlePose === "playfulPout"
          ? -0.07
          : Math.sin(t * 0.85) * 0.035;
    const talkNod = this.amplitude > 0.05 ? Math.sin(t * 9.5) * 0.045 * this.amplitude : 0;
    const dangleTilt = this.isDraggingBody ? Math.sin(t * 11) * 0.12 : 0;
    const gestureTilt =
      this.elapsed < this.headpatUntil
        ? this.headpatTilt
        : this.gesture === "tilt" || this.elapsed < this.flusteredUntil
          ? Math.sin(t * 3.0) * 0.085
          : 0;

    const neck = this.getBone("neck");
    if (neck) {
      neck.rotation.y = this.lookYaw * 0.25;
      neck.rotation.x = this.lookPitch * 0.25;
    }
    const head = this.getBone("head");
    if (head) {
      head.rotation.y = this.lookYaw * 0.55;
      head.rotation.x = this.lookPitch * 0.55 + talkNod + musicBob;
      head.rotation.z = idleTilt + gestureTilt + dangleTilt;
    }
    for (const eyeName of ["leftEye", "rightEye"]) {
      const eye = this.getBone(eyeName);
      if (eye) {
        eye.rotation.y = this.lookYaw * 0.45;
        eye.rotation.x = this.lookPitch * 0.45;
      }
    }

    // Arms: relaxed float + idle deck + playful cursor hand reach + drag spring-back
    for (const side of ["left", "right"]) {
      const sign = side === "left" ? 1 : -1;
      const offset = this.armOffset[side];
      if (this.dragArm !== side) {
        // Subtle "grab the cursor" reach when pointer lingers near that hand
        const nearHand =
          !this.ecoPaused &&
          this.elapsed - this.lastPointerMoveAt < 2.0 &&
          (side === "left" ? this.pointerNDC.x < -0.25 : this.pointerNDC.x > 0.25) &&
          this.pointerNDC.y > -0.35 &&
          this.pointerNDC.y < 0.35;
        const reachZ = nearHand ? -0.22 * sign * s : 0;
        const reachX = nearHand ? -0.25 : 0;
        offset.z = damp(offset.z, reachZ, 5.5, delta);
        offset.x = damp(offset.x, reachX, 5.5, delta);
        offset.elbow = damp(offset.elbow, nearHand ? -0.2 * sign : 0, 5.5, delta);
      }

      const armFloat = Math.sin(t * 1.9 + (side === "left" ? 0 : 0.4)) * 0.02 * sign * s;
      const waveLift =
        side === "right" && this.idlePose === "shyWave"
          ? -0.28 * s + Math.sin(t * 5.2) * 0.08 * s
          : 0;
      const stretchLift = this.idlePose === "sleepyStretch" ? -0.22 * sign * s : 0;
      const dangleSpread = this.isDraggingBody ? -0.42 * sign * s : 0;
      const cheerLift =
        this.emotion === "excited" || this.gesture === "cheer" || this.idlePose === "happyBounce"
          ? Math.abs(Math.sin(t * 4.5)) * 0.09 * sign * s
          : 0;

      const upperName = `${side}UpperArm`;
      const upper = this.getBone(upperName);
      const upperBase = this.baseBoneRot.get(upperName);
      if (upper && upperBase) {
        upper.rotation.x = upperBase.x + offset.x;
        upper.rotation.z = upperBase.z + armFloat - cheerLift + waveLift + stretchLift + dangleSpread + offset.z;
      }

      const lowerName = `${side}LowerArm`;
      const lower = this.getBone(lowerName);
      const lowerBase = this.baseBoneRot.get(lowerName);
      if (lower && lowerBase) {
        const chinLift = side === "right" && this.idlePose === "thinkingChin" ? -0.55 : 0;
        lower.rotation.y = lowerBase.y + offset.elbow + chinLift;
      }

      const shoulder = this.getBone(`${side}Shoulder`);
      if (shoulder) {
        const lift =
          this.isDraggingBody || this.emotion === "surprised"
            ? 0.06
            : this.emotion === "excited"
              ? 0.035
              : 0;
        shoulder.rotation.z = damp(shoulder.rotation.z, lift * sign * s, 8, delta);
      }
    }

    // Gentle bounce on happy / music groove
    const bounceY =
      this.idlePose === "happyBounce"
        ? Math.abs(Math.sin(t * 3.8)) * 0.015
        : this.isSitting
          ? -0.22
          : 0;
    this.vrm.scene.position.y = damp(this.vrm.scene.position.y, bounceY + musicBob * 0.25, 6, delta);
  }

  render(time) {
    if (!this.running || !this.renderer) return;
    this.frameId = requestAnimationFrame((next) => this.render(next));
    if (time - this.lastFrame < 1000 / this.fps) return;
    this.lastFrame = time;

    const delta = Math.min(this.clock.getDelta(), 0.05);
    this.elapsed += delta;

    // Smooth RMS lip-sync envelope
    const rate = this.targetAmplitude > this.amplitude ? 0.65 : 0.45;
    this.amplitude += (this.targetAmplitude - this.amplitude) * rate;
    if (this.amplitude < 0.02 && this.targetAmplitude === 0) this.amplitude = 0;
    this.vrm?.expressionManager?.setValue("aa", this.amplitude);

    if (this.vrm) {
      this.updateChibiEasterEgg(delta);
      this.updateBlink(delta);
      this.updateProceduralPose(delta);
      this.vrm.update(delta);
    }
    this.renderer.render(this.scene, this.camera);
  }

  dispose() {
    this.running = false;
    cancelAnimationFrame(this.frameId);
    if (this.vrm) {
      VRMUtils.deepDispose(this.vrm.scene);
      this.scene?.remove(this.vrm.scene);
    }
    this.vrm = null;
    this.pickMeshes = [];
    this.baseBoneRot.clear();
    this.renderer?.dispose();
    this.renderer = null;
    this.scene = null;
    this.camera = null;
  }
}
