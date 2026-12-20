use hyuu_core::morph::MorphModel;
fn main(){
  let b=std::fs::read("app/public/assets/realistic.hyab").unwrap();
  let m=MorphModel::from_bytes(&b).unwrap();
  let p=m.pack();
  let sk=hyuu_core::rig::ue_skeleton(p,&p.positions);
  for n in ["pelvis","spine_01","spine_02","spine_03","spine_04","spine_05","neck_01","neck_02","head","clavicle_l","upperarm_l","lowerarm_l","hand_l","thigh_l","calf_l","foot_l","ball_l","eye_l"]{
    let i=sk.index(n).unwrap(); let bo=&sk.bones[i]; println!("{n:12} head {:?} tail {:?}", bo.head, bo.tail);
  }
  let mask=m.body_mask();
  let body: Vec<usize>=(0..p.positions.len()).filter(|&v| mask[v]).collect();
  let ys: Vec<f32>=body.iter().map(|&v| p.positions[v][1]).collect();
  println!("body verts {} miny {} maxy {}", body.len(), ys.iter().cloned().fold(9.,f32::min), ys.iter().cloned().fold(-9.,f32::max));
  // crotch: min y with |x|<0.008 above knee
  let knee=sk.bones[sk.index("calf_l").unwrap()].head[1];
  let crotch=body.iter().map(|&v| p.positions[v]).filter(|q| q[0].abs()<0.008 && q[1]>knee).map(|q| q[1]).fold(9.,f32::min);
  println!("crotch {crotch}");
  // front profile z max per y slab along x~0
  let mut y=crotch; while y<1.75 { let z=body.iter().map(|&v| p.positions[v]).filter(|q| q[0].abs()<0.03 && (q[1]-y).abs()<0.01).map(|q| q[2]).fold(-9.,f32::max);
    let zb=body.iter().map(|&v| p.positions[v]).filter(|q| q[0].abs()<0.03 && (q[1]-y).abs()<0.01).map(|q| q[2]).fold(9.,f32::min);
    let w=body.iter().map(|&v| p.positions[v]).filter(|q| (q[1]-y).abs()<0.01 && q[0].abs()<0.25).map(|q| q[0].abs()).fold(0.,f32::max);
    println!("y {:.3} front z {:.3} back z {:.3} halfwidth {:.3}", y, z, zb, w); y+=0.04; }
  let apex=body.iter().map(|&v| p.positions[v]).filter(|q| q[0]>0.04 && q[0]<0.13 && q[1]>0.2 && q[1]<0.5).fold([0.,0.,-9.],|a:[f32;3],q| if q[2]>a[2]{q}else{a});
  println!("breast apex {:?}", apex);
  let ear=body.iter().map(|&v| p.positions[v]).filter(|q| q[0]>0.06 && q[1]>0.65).fold([0.,0.,0.],|a:[f32;3],q| if q[0]>a[0]{q}else{a});
  println!("ear outermost {:?}", ear);
  let nose=body.iter().map(|&v| p.positions[v]).filter(|q| q[1]>0.6).fold([0.,0.,-9.],|a:[f32;3],q| if q[2]>a[2]{q}else{a});
  println!("nose tip {:?}", nose);
  let chin=body.iter().map(|&v| p.positions[v]).filter(|q| q[1]>0.55 && q[0].abs()<0.01 && q[2]>0.05).fold([0.,9.,0.],|a:[f32;3],q| if q[1]<a[1]{q}else{a});
  println!("chin-ish lowest front {:?}", chin);
  println!("groups {:?}", p.vertex_groups.iter().map(|g| g.name.as_str()).filter(|n| !n.starts_with("joint")).collect::<Vec<_>>());
  println!("face groups {:?}", p.render.face_groups.iter().map(|g| (g.name.as_str(), g.count)).collect::<Vec<_>>());
}
#[allow(dead_code)]
fn x(){}
