use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        vec3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// Of length one; nothing stays nothing.
    pub fn normalized(self) -> Self {
        let length = self.length();
        if length < 1e-12 { self } else { self * (1. / length) }
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        vec3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        self + -o
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        vec3(-self.x, -self.y, -self.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        vec3(self.x * by, self.y * by, self.z * by)
    }
}

/// Moves, turns and scales. Each step added applies before the ones already there, as in a chain of joints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat {
    /// Three rows; the last of each is the offset
    rows: [[f32; 4]; 3],
}

impl Mat {
    pub const IDENTITY: Self = Self {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
    };

    #[must_use]
    pub fn translate(self, by: Vec3) -> Self {
        let mut out = self;
        for row in &mut out.rows {
            row[3] += row[0] * by.x + row[1] * by.y + row[2] * by.z;
        }
        out
    }

    #[must_use]
    pub fn scale(self, by: Vec3) -> Self {
        let mut out = self;
        for row in &mut out.rows {
            row[0] *= by.x;
            row[1] *= by.y;
            row[2] *= by.z;
        }
        out
    }

    fn turn(self, degrees: f32, from: usize, to: usize) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut out = self;
        for row in &mut out.rows {
            let (a, b) = (row[from], row[to]);
            row[from] = a * cos + b * sin;
            row[to] = b * cos - a * sin;
        }
        out
    }

    #[must_use]
    pub fn rotate_x(self, degrees: f32) -> Self {
        self.turn(degrees, 1, 2)
    }

    #[must_use]
    pub fn rotate_y(self, degrees: f32) -> Self {
        self.turn(degrees, 2, 0)
    }

    #[must_use]
    pub fn rotate_z(self, degrees: f32) -> Self {
        self.turn(degrees, 0, 1)
    }

    /// Turns around a point instead of the origin.
    #[must_use]
    pub fn around(self, pivot: Vec3, turn: impl FnOnce(Self) -> Self) -> Self {
        turn(self.translate(pivot)).translate(-pivot)
    }

    pub fn map(&self, p: Vec3) -> Vec3 {
        let at = |row: &[f32; 4]| row[0] * p.x + row[1] * p.y + row[2] * p.z + row[3];
        vec3(at(&self.rows[0]), at(&self.rows[1]), at(&self.rows[2]))
    }

    /// Like `map` for a direction: without the offset
    pub fn map_vector(&self, p: Vec3) -> Vec3 {
        let at = |row: &[f32; 4]| row[0] * p.x + row[1] * p.y + row[2] * p.z;
        vec3(at(&self.rows[0]), at(&self.rows[1]), at(&self.rows[2]))
    }

    pub fn inverted(&self) -> Option<Self> {
        let r = &self.rows;
        let row = |i: usize| vec3(r[i][0], r[i][1], r[i][2]);
        let (a, b, c) = (row(0), row(1), row(2));
        let (bc, ca, ab) = (b.cross(c), c.cross(a), a.cross(b));
        let det = a.dot(bc);
        if det.abs() < 1e-12 {
            return None;
        }
        let k = 1. / det;
        let mut out = Self {
            rows: [
                [bc.x * k, ca.x * k, ab.x * k, 0.],
                [bc.y * k, ca.y * k, ab.y * k, 0.],
                [bc.z * k, ca.z * k, ab.z * k, 0.],
            ],
        };
        let back = out.map(vec3(r[0][3], r[1][3], r[2][3]));
        out.rows[0][3] = -back.x;
        out.rows[1][3] = -back.y;
        out.rows[2][3] = -back.z;
        Some(out)
    }
}

impl Mul for Mat {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        let mut rows = [[0.; 4]; 3];
        for (row, out) in self.rows.iter().zip(&mut rows) {
            for (column, cell) in out.iter_mut().enumerate() {
                *cell = row[0] * o.rows[0][column] + row[1] * o.rows[1][column] + row[2] * o.rows[2][column];
            }
            out[3] += row[3];
        }
        Self { rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) {
        assert!((a - b).length() < 1e-4, "{a:?} is not {b:?}");
    }

    #[test]
    fn turns_go_the_right_way_round() {
        close(Mat::IDENTITY.rotate_x(90.).map(vec3(0., 1., 0.)), vec3(0., 0., 1.));
        close(Mat::IDENTITY.rotate_y(90.).map(vec3(0., 0., 1.)), vec3(1., 0., 0.));
        close(Mat::IDENTITY.rotate_z(90.).map(vec3(1., 0., 0.)), vec3(0., 1., 0.));
    }

    #[test]
    fn steps_chain_and_can_be_undone() {
        let m = Mat::IDENTITY
            .translate(vec3(1., 2., 3.))
            .rotate_y(30.)
            .scale(vec3(1., -1., 2.))
            .rotate_x(-70.);
        let p = vec3(4., -5., 6.);
        close(m.inverted().expect("not flat").map(m.map(p)), p);
        close((m * Mat::IDENTITY.rotate_z(20.)).map(p), m.map(Mat::IDENTITY.rotate_z(20.).map(p)));
        let about = Mat::IDENTITY.around(vec3(0., 24., 0.), |m| m.rotate_x(45.));
        close(about.map(vec3(3., 24., 0.)), vec3(3., 24., 0.));
    }
}
