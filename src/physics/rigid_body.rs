//! A minimal rigid body: accumulate forces and torques, then integrate with semi-implicit Euler.
//! Its position is a reference point fixed in the body, which its centre of mass may be
//! offset from (a load that changes, like the fuel).

use bevy::prelude::*;

#[derive(Clone, Debug)]
pub struct RigidBody {
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    /// World-space angular velocity.
    pub angular_velocity: Vec3,
    pub mass: f32,
    /// Principal moments of inertia about the centre of mass, in body space (the body axes
    /// are taken as the principal axes).
    pub inertia: Vec3,
    /// The centre of mass, from the reference point in body space.
    pub center: Vec3,
    /// After a hard hit, how long yet its spin stays held under `collision::MAX_SPIN` (s;
    /// see `collision::resolve`, `hold_spin`).
    pub wreck: f32,
    /// Forces, and torques about the reference point.
    force: Vec3,
    torque: Vec3,
}

impl RigidBody {
    pub fn new(position: Vec3, rotation: Quat, mass: f32, inertia: Vec3) -> Self {
        Self {
            position,
            rotation,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            mass,
            inertia,
            center: Vec3::ZERO,
            wreck: 0.0,
            force: Vec3::ZERO,
            torque: Vec3::ZERO,
        }
    }

    /// Inertia of a solid box with the given full extents.
    pub fn box_inertia(mass: f32, size: Vec3) -> Vec3 {
        let s = size * size;
        Vec3::new(s.y + s.z, s.x + s.z, s.x + s.y) * (mass / 12.0)
    }

    pub fn add_force(&mut self, force: Vec3) {
        self.force += force;
    }

    pub fn add_torque(&mut self, torque: Vec3) {
        self.torque += torque;
    }

    /// Adds a force acting at the centre of mass (like gravity).
    pub fn add_force_at_center(&mut self, force: Vec3) {
        self.force += force;
        self.torque += (self.rotation * self.center).cross(force);
    }

    /// Changes the mass by `mass` at `at` (body space, from the reference point), and moves
    /// the centre of mass and the inertia with it (only the principal moments).
    pub fn load(&mut self, mass: f32, at: Vec3) {
        // Inertia of a point mass about the axes through a point `d` away from it.
        let point = |mass: f32, d: Vec3| {
            let s = d * d;
            Vec3::new(s.y + s.z, s.x + s.z, s.x + s.y) * mass
        };
        let total = self.mass + mass;
        let center = (self.center * self.mass + at * mass) / total;
        self.inertia += point(self.mass, center - self.center) + point(mass, center - at);
        // Removing mass from beyond the centre takes off inertia; it can't go negative.
        self.inertia = self.inertia.max(Vec3::splat(1e-3));
        self.mass = total;
        self.center = center;
    }

    /// Where the centre of mass is in the world.
    pub fn center_of_mass(&self) -> Vec3 {
        self.position + self.rotation * self.center
    }

    /// Velocity of the body's point at `point` (world).
    pub fn velocity_at(&self, point: Vec3) -> Vec3 {
        self.velocity + self.angular_velocity.cross(point - self.position)
    }

    /// The inverse inertia applied to a world-space vector.
    fn inverse_inertia(&self, v: Vec3) -> Vec3 {
        self.rotation * ((self.rotation.inverse() * v) / self.inertia)
    }

    /// How much an impulse along `normal` (unit) at `point` changes the point's speed
    /// along it, per unit of impulse (1/kg).
    pub fn inverse_mass_at(&self, point: Vec3, normal: Vec3) -> f32 {
        let arm = point - self.center_of_mass();
        1.0 / self.mass + normal.dot(self.inverse_inertia(arm.cross(normal)).cross(arm))
    }

    /// Changes the velocities at once by an `impulse` (N·s) at `point` (world).
    pub fn apply_impulse(&mut self, impulse: Vec3, point: Vec3) {
        let center = self.center_of_mass();
        let center_velocity = self.velocity_at(center) + impulse / self.mass;
        self.angular_velocity += self.inverse_inertia((point - center).cross(impulse));
        self.velocity = center_velocity - self.angular_velocity.cross(center - self.position);
    }

    /// Its kinetic energy (J): the centre of mass's motion and the spin about it.
    pub fn kinetic_energy(&self) -> f32 {
        let w = self.rotation.inverse() * self.angular_velocity;
        let v = self.velocity_at(self.center_of_mass());
        0.5 * (self.mass * v.length_squared() + (self.inertia * w * w).element_sum())
    }

    /// Its spin held under `max` (rad/s), its centre of mass moving on as fast; whether it
    /// was over.
    pub fn hold_spin(&mut self, max: f32) -> bool {
        let spin = self.angular_velocity.length();
        if spin <= max {
            return false;
        }
        let center = self.velocity_at(self.center_of_mass());
        self.angular_velocity *= max / spin;
        self.velocity = center - self.angular_velocity.cross(self.rotation * self.center);
        true
    }

    /// The pose this body will have after `dt` if its velocities stay constant.
    pub fn extrapolate(&self, dt: f32) -> (Vec3, Quat) {
        (
            self.position + self.velocity * dt,
            rotate_by(self.rotation, self.angular_velocity * dt),
        )
    }

    #[cfg(test)]
    pub fn integrate(&mut self, dt: f32) {
        self.integrate_velocity(dt);
        self.integrate_position(dt);
    }

    /// The first half of a step: the forces change the velocities (contacts are resolved
    /// after this, before the body moves).
    pub fn integrate_velocity(&mut self, dt: f32) {
        // The centre of mass moves with the forces; the torque about it turns the body.
        let center = self.rotation * self.center;
        let center_velocity =
            self.velocity + self.angular_velocity.cross(center) + self.force / self.mass * dt;

        // Euler's equations in body space: the gyroscopic term ω × Iω implicitly, then the
        // torque.
        let w = gyroscopic(
            self.rotation.inverse() * self.angular_velocity,
            self.inertia,
            dt,
        );
        let tau = self.rotation.inverse() * (self.torque - center.cross(self.force));
        self.angular_velocity = self.rotation * (w + tau / self.inertia * dt);

        self.velocity = center_velocity - self.angular_velocity.cross(center);
        self.force = Vec3::ZERO;
        self.torque = Vec3::ZERO;
    }

    /// The second half of a step: the body moves with its velocities.
    pub fn integrate_position(&mut self, dt: f32) {
        self.position += self.velocity * dt;
        self.rotation = rotate_by(self.rotation, self.angular_velocity * dt);
    }
}

/// The body-space angular velocity `w` after `dt` of turning freely (I ω̇ = −ω × Iω),
/// implicitly: one Newton step on I (ω' − ω) + dt ω' × Iω' = 0. Taken explicitly, a body
/// spinning fast gains energy every step and can blow up (the hatch tumbling at 29 rad/s
/// about its length: to NaN within 3 s); implicitly it loses some instead (a share of the
/// order (ω dt)² per step: 17 % in 3 s there), next to nothing at the spins of driving.
fn gyroscopic(w: Vec3, inertia: Vec3, dt: f32) -> Vec3 {
    let skew = |a: Vec3| {
        Mat3::from_cols(
            Vec3::new(0.0, a.z, -a.y),
            Vec3::new(-a.z, 0.0, a.x),
            Vec3::new(a.y, -a.x, 0.0),
        )
    };
    let inertia_matrix = Mat3::from_diagonal(inertia);
    let momentum = inertia * w;
    let residual = dt * w.cross(momentum);
    let jacobian = inertia_matrix + (skew(w) * inertia_matrix - skew(momentum)) * dt;
    w - jacobian.inverse() * residual
}

/// Applies a world-space rotation vector (axis × angle) to an orientation.
fn rotate_by(rotation: Quat, rotation_vector: Vec3) -> Quat {
    (Quat::from_scaled_axis(rotation_vector) * rotation).normalize()
}

// The motion and the hold on its spin; the mass and its balance follow from the setup and the fuel (`Car::load_fuel`),
// and the forces are cleared every step.
crate::snapshot::snapshot!(RigidBody {
    position,
    rotation,
    velocity,
    angular_velocity,
    wreck
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_moves_the_centre_of_mass() {
        let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, 900.0, Vec3::splat(500.0));
        body.load(100.0, Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(body.mass, 1000.0);
        assert!((body.center.z - 0.1).abs() < 1e-6);
        // 900 kg 0.1 m and 100 kg 0.9 m from the new centre.
        assert!((body.inertia.x - (500.0 + 9.0 + 81.0)).abs() < 1e-3);
        assert_eq!(body.inertia.z, 500.0);
        body.load(-100.0, Vec3::new(0.0, 0.0, 1.0));
        assert!(body.center.length() < 1e-6 && (body.inertia.x - 500.0).abs() < 1e-2);
    }

    #[test]
    fn a_force_through_the_centre_of_mass_doesnt_turn_it() {
        let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, 900.0, Vec3::splat(500.0));
        body.load(100.0, Vec3::new(0.0, 0.0, 1.0));
        for _ in 0..100 {
            body.add_force_at_center(Vec3::new(0.0, -9810.0, 0.0));
            body.integrate(0.01);
        }
        assert!(
            body.angular_velocity.length() < 1e-5,
            "{}",
            body.angular_velocity
        );
        assert!((body.velocity.y + 9.81).abs() < 1e-3);
        // Pushed at the reference point instead, it turns.
        body.add_force(Vec3::new(1000.0, 0.0, 0.0));
        body.integrate(0.01);
        assert!(body.angular_velocity.y.abs() > 1e-3);
    }

    /// Tumbling freely, a body never gains energy, however fast it spins and about whichever
    /// axis (explicitly, the hatch's body at 29 rad/s about its length went to NaN in 3 s),
    /// and at a spin of driving keeps nearly all of it. (Fast about its middle axis, where
    /// it flips over and over, it loses most: 20 rad/s, 62 % in 3 s.)
    #[test]
    fn a_body_tumbling_freely_gains_no_energy() {
        let inertia = Vec3::new(1283.0, 1408.0, 192.0);
        let tumble = |spin: Vec3| {
            let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, 1060.0, inertia);
            body.angular_velocity = spin;
            let before = body.kinetic_energy();
            let mut most = before;
            for _ in 0..360 {
                body.integrate(1.0 / 120.0);
                most = most.max(body.kinetic_energy());
            }
            (before, most, body.kinetic_energy())
        };
        for spin in [
            Vec3::new(-3.5, -3.3, -28.5),
            Vec3::new(20.0, 2.0, 1.0),
            Vec3::new(1.0, 15.0, 3.0),
        ] {
            let (before, most, _) = tumble(spin);
            assert!(most <= before * 1.0001, "{spin}: {before} J, up to {most}");
        }
        let (before, _, after) = tumble(Vec3::new(0.3, 1.0, 0.2));
        assert!(after > 0.999 * before, "{before} J, {after} left");
    }
}
