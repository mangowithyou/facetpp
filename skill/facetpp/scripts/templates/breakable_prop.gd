extends RigidBody3D
## Shootable, Movable & Breakable Prop for Godot 4.7 Shooting Games.
## Attach to crates, planks, bottles, glass panes, or explosive red barrels.
signal shattered(prop: Node3D, hit_pos: Vector3)

@export var max_hp: float = 35.0
@export var is_explosive: bool = false
@export var explosion_radius: float = 5.5
@export var explosion_impulse: float = 18.0
@export var debris_count: int = 6
@export var debris_ttl: float = 5.0
@export var chunk_mesh: Mesh
@export var chunk_material: Material

var _hp: float
var _broken: bool = false

func _ready() -> void:
	_hp = max_hp
	can_sleep = true
	contact_monitor = false

func on_bullet_hit(damage: float, hit_pos: Vector3, hit_dir: Vector3, impulse_strength: float = 6.0) -> void:
	if _broken:
		return
	apply_impulse(hit_dir.normalized() * impulse_strength, hit_pos - global_position)
	_hp -= damage
	if _hp <= 0.0:
		_shatter(hit_pos, hit_dir)

func _shatter(hit_pos: Vector3, hit_dir: Vector3) -> void:
	if _broken:
		return
	_broken = true
	shattered.emit(self, hit_pos)
	var root := get_tree().current_scene
	if root == null:
		queue_free()
		return
	if is_explosive:
		_explode(hit_pos)
	var shared_mesh: Mesh = chunk_mesh if chunk_mesh else BoxMesh.new()
	for i in range(debris_count):
		var d := RigidBody3D.new()
		var chunk_size := Vector3(randf_range(0.14, 0.30), randf_range(0.08, 0.18), randf_range(0.12, 0.28))
		var mi := MeshInstance3D.new()
		mi.mesh = shared_mesh
		if chunk_mesh == null:
			mi.scale = chunk_size
		if chunk_material:
			mi.material_override = chunk_material
		var cs := CollisionShape3D.new()
		var bs := BoxShape3D.new()
		bs.size = chunk_size
		cs.shape = bs
		d.add_child(mi)
		d.add_child(cs)
		d.mass = 0.6
		d.can_sleep = true
		d.collision_layer = 4
		d.collision_mask = 1
		root.add_child(d)
		d.global_position = global_position + Vector3(randf_range(-0.25, 0.25), randf_range(0.05, 0.35), randf_range(-0.25, 0.25))
		d.apply_central_impulse(hit_dir.normalized() * randf_range(2.5, 6.0) + Vector3(randf_range(-3, 3), randf_range(2.0, 5.5), randf_range(-3, 3)))
		get_tree().create_timer(debris_ttl).timeout.connect(func(): if is_instance_valid(d): d.queue_free())
	queue_free()

func _explode(origin: Vector3) -> void:
	var shape := SphereShape3D.new()
	shape.radius = explosion_radius
	var qp := PhysicsShapeQueryParameters3D.new()
	qp.shape = shape
	qp.transform = Transform3D(Basis.IDENTITY, origin)
	qp.collide_with_bodies = true
	for hit in get_world_3d().direct_space_state.intersect_shape(qp, 24):
		var col: Node = hit["collider"]
		if col == self or not is_instance_valid(col):
			continue
		var delta := (col as Node3D).global_position - origin
		var dist := maxf(delta.length(), 0.25)
		var falloff := clampf(1.0 - dist / explosion_radius, 0.0, 1.0)
		if col is RigidBody3D:
			(col as RigidBody3D).apply_central_impulse(delta.normalized() * explosion_impulse * falloff + Vector3.UP * 4.0 * falloff)
		if col.has_method("on_bullet_hit"):
			col.on_bullet_hit(85.0 * falloff, (col as Node3D).global_position, delta.normalized(), 0.0)
