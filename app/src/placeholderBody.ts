// A stand-in body made of capsules, used until the MakeHuman base mesh is
// imported (phase 2). It reacts to the main options so the controls can be
// tried out, and it is fitted to the exact height the same way the core does:
// measure sole-to-crown, scale uniformly, put the soles on y = 0.

import * as THREE from "three";
import type { CharacterSpec } from "./types";

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export function buildPlaceholderBody(spec: CharacterSpec, material: THREE.Material): THREE.Group {
  const g = spec.global;
  const f = spec.frame;
  const p = g.proportions;
  const body = new THREE.Group();

  const male = g.sex;
  const fat = g.body_fat - 0.5; // -0.5..0.5
  const muscle = g.muscle - 0.5;
  const childness = THREE.MathUtils.clamp((16 - g.age_years) / 15, 0, 1);

  // Rough adult proportions in metres for a ~1.7 m body; scaled to the exact height at the end.
  const headR = 0.11 * (1 + 0.25 * p.head_size + 0.45 * childness);
  const legLen = 0.82 * (1 + 0.15 * p.leg_length - 0.15 * childness);
  const torsoLen = 0.52 * (1 + 0.15 * p.torso_length);
  const armLen = 0.62 * (1 + 0.15 * p.arm_length);
  const neckLen = 0.08 * (1 + 0.5 * f.neck_length);
  const shoulderHalf = lerp(0.17, 0.21, male) * (1 + 0.2 * f.shoulder_width) * (1 + 0.1 * muscle);
  const hipHalf = lerp(0.18, 0.15, male) * (1 + 0.2 * f.hip_width) * (1 + 0.25 * fat);
  const limbR = 0.05 * (1 + 0.6 * fat + 0.4 * muscle);
  const torsoR = 0.13 * (1 + 0.7 * fat + 0.2 * muscle);

  const capsule = (radius: number, length: number) =>
    new THREE.Mesh(new THREE.CapsuleGeometry(radius, Math.max(length - 2 * radius, 0.001), 6, 16), material);

  const hipY = legLen;
  const shoulderY = hipY + torsoLen;

  // Legs
  for (const side of [-1, 1]) {
    const leg = capsule(limbR * 1.3, legLen);
    leg.position.set(side * hipHalf * 0.55, legLen / 2, 0);
    body.add(leg);
    const foot = capsule(limbR * 0.8, 0.24);
    foot.rotation.x = Math.PI / 2;
    foot.position.set(side * hipHalf * 0.55, limbR * 0.8, 0.06);
    body.add(foot);
  }

  // Pelvis + torso + bust
  const pelvis = new THREE.Mesh(new THREE.SphereGeometry(1, 24, 16), material);
  pelvis.scale.set(hipHalf * 1.05, 0.12, torsoR * 0.95);
  pelvis.position.set(0, hipY + 0.04, 0);
  body.add(pelvis);

  const torso = capsule(torsoR, torsoLen);
  torso.scale.set((shoulderHalf * 0.95) / torsoR, 1, 0.8);
  torso.position.set(0, hipY + torsoLen / 2 + 0.02, 0);
  torso.rotation.x = 0.15 * f.posture;
  body.add(torso);

  const maturity = THREE.MathUtils.clamp((g.age_years - 10) / 8, 0, 1); // develops from ~10 to ~18
  const bust = g.bust_size * lerp(1, 0.3, male) * maturity;
  if (bust > 0.05) {
    for (const side of [-1, 1]) {
      const b = new THREE.Mesh(new THREE.SphereGeometry(0.06 + 0.035 * bust, 16, 12), material);
      b.position.set(side * shoulderHalf * 0.42, shoulderY - 0.17, torsoR * 0.62);
      body.add(b);
    }
  }

  // Arms
  for (const side of [-1, 1]) {
    const arm = capsule(limbR, armLen);
    arm.position.set(side * (shoulderHalf + limbR), shoulderY - armLen / 2, 0);
    arm.rotation.z = side * 0.08;
    body.add(arm);
    const hand = capsule(limbR * 0.75, 0.17);
    hand.position.set(side * (shoulderHalf + limbR * 1.6), shoulderY - armLen - 0.07, 0);
    body.add(hand);
  }

  // Neck + head
  const neck = capsule(0.05 * (1 + 0.4 * f.neck_thickness + 0.3 * muscle), neckLen + 0.06);
  neck.position.set(0, shoulderY + neckLen / 2, 0);
  body.add(neck);
  const head = new THREE.Mesh(new THREE.SphereGeometry(headR, 32, 24), material);
  head.scale.set(0.9, 1.1, 1);
  head.position.set(0, shoulderY + neckLen + headR * 1.0, 0.01);
  body.add(head);

  fitToHeight(body, spec.global.height_cm);
  return body;
}

/** Uniformly scales `body` so it is exactly `heightCm` tall with the soles on y = 0. */
export function fitToHeight(body: THREE.Object3D, heightCm: number): void {
  body.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(body, true);
  const measured = box.max.y - box.min.y;
  const s = heightCm / 100 / measured;
  body.scale.setScalar(s);
  body.position.y = -box.min.y * s;
}
