/*
mathlib_harness.c -- parity harness for the engine math domain
(ref/mathlib.c).

Reads a case file on stdin; every line is one case:

    mathlib <op> <arg>...

All arguments are hex-encoded bytes, space separated (arg[0] is the group,
arg[1] the op). One line of lowercase hex is written to stdout per case.
rust/src/bin/harness.rs mirrors this protocol op for op;
scripts/checks/gen.py generates the cases from a seed.

Floats travel and come back as their four bytes in memory order (little
endian on the pinned platform), so every bit pattern -- including NaN
payloads, infinities and denormals -- is compared exactly. Ints travel as
four bytes little endian.

Only deterministic operations are generated. The generator emits finite
floats only (no infinities, no NaNs): gcc and rustc/LLVM disagree on
which NaN payload survives when an expression combines two NaN operands
(they pick different operand orders for addss/subss/mulss), and on the
constant NaN they fold invalid operations to -- codegen differences a
faithful port cannot control. With finite inputs every case has the
same determinate answer on both sides. The generator also keeps away
from the inputs the C original handles by contract violation or not at
all (they would be undefined or loop forever on both sides):
  - BoxOnPlaneSide signbits 0..7 only (8..255 call BOPS_Error -> Sys_Error)
  - FloorDivMod denominators > 0 (<= 0 calls Sys_Error)
  - Q_log2 non-negative values (negatives loop forever: val >>= 1 stays
    negative)
  - GreatestCommonDivisor non-negative values (mixed signs can recurse
    forever, e.g. GCD(-3, 2))
  - anglemod magnitudes small enough that the (int) cast of
    a * (65536/360.0) stays inside 32 bits (no NaNs: the cast of NaN is
    undefined in C and saturates to 0 in Rust)
BOPS_Error and Sys_Error themselves are not generated.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include "quakedef.h"

/* the reference under test */
void ProjectPointOnPlane (vec3_t dst, const vec3_t p, const vec3_t normal);
void PerpendicularVector (vec3_t dst, const vec3_t src);
void RotatePointAroundVector (vec3_t dst, const vec3_t dir, const vec3_t point, float degrees);
float anglemod (float a);
int BoxOnPlaneSide (vec3_t emins, vec3_t emaxs, mplane_t *p);
void AngleVectors (vec3_t angles, vec3_t forward, vec3_t right, vec3_t up);
int VectorCompare (vec3_t v1, vec3_t v2);
void VectorMA (vec3_t veca, float scale, vec3_t vecb, vec3_t vecc);
vec_t _DotProduct (vec3_t v1, vec3_t v2);
void _VectorSubtract (vec3_t veca, vec3_t vecb, vec3_t out);
void _VectorAdd (vec3_t veca, vec3_t vecb, vec3_t out);
void _VectorCopy (vec3_t in, vec3_t out);
void CrossProduct (vec3_t v1, vec3_t v2, vec3_t cross);
vec_t Length (vec3_t v);
float VectorNormalize (vec3_t v);
void VectorInverse (vec3_t v);
void VectorScale (vec3_t in, vec_t scale, vec3_t out);
int Q_log2 (int val);
void R_ConcatRotations (float in1[3][3], float in2[3][3], float out[3][3]);
void R_ConcatTransforms (float in1[3][4], float in2[3][4], float out[3][4]);
void FloorDivMod (double numer, double denom, int *quotient, int *rem);
int GreatestCommonDivisor (int i1, int i2);
fixed16_t Invert24To16 (fixed16_t val);

/* ------------------------------------------------------------------ */

static void phex (const void *data, int len)
{
	const byte *p = (const byte *)data;
	int i;

	for (i = 0; i < len; i++)
		printf ("%02x", p[i]);
}

static int unhex (char c)
{
	if (c >= '0' && c <= '9')
		return c - '0';
	if (c >= 'a' && c <= 'f')
		return c - 'a' + 10;
	if (c >= 'A' && c <= 'F')
		return c - 'A' + 10;
	fprintf (stderr, "unhex: bad digit '%c'\n", c);
	exit (4);
}

/* decode one hex token (up to the next space) into buf; returns length.
   "-" is an empty argument (gen.py writes it that way) */
static int decode (const char *s, byte *buf, int max)
{
	int n = 0;

	if (s[0] == '-' && (s[1] == 0 || s[1] == ' '))
	{
		buf[0] = 0;
		return 0;
	}
	while (*s && *s != ' ')
	{
		if (n + 1 >= max || !s[1])
		{
			fprintf (stderr, "decode: overflow\n");
			exit (4);
		}
		buf[n++] = (unhex (*s) << 4) | unhex (s[1]);
		s += 2;
	}
	buf[n] = 0;
	return n;
}

#define ARGBUF 8192
#define MAXARGS 32

/* hex args live at argbuf[2..], so the arrays are two longer */
static byte argbuf[MAXARGS + 2][ARGBUF];
static int arglens[MAXARGS + 2];
static int nargs;

static char group_buf[64], op_buf[64];

static void split_args (char *line)
{
	char *p = line;
	int n = 0;

	nargs = 0;
	/* first two tokens are plain text: group and op */
	while (*p && *p != ' ' && n < 63)
		group_buf[n++] = *p++;
	group_buf[n] = 0;
	while (*p == ' ')
		p++;
	n = 0;
	while (*p && *p != ' ' && n < 63)
		op_buf[n++] = *p++;
	op_buf[n] = 0;
	while (*p == ' ')
		p++;
	/* the rest are hex bytes */
	while (*p)
	{
		int len;

		if (nargs >= MAXARGS)
		{
			fprintf (stderr, "too many args\n");
			exit (4);
		}
		len = strlen (p);
		/* hex args live at argbuf[2..]: the op indices below assume it */
		arglens[nargs + 2] = decode (p, argbuf[nargs + 2], len / 2 + 1);
		nargs++;
		while (*p && *p != ' ')
			p++;
		while (*p == ' ')
			p++;
	}
}

static void out_i (int v)
{
	byte b[4];

	b[0] = v & 0xff;
	b[1] = (v >> 8) & 0xff;
	b[2] = (v >> 16) & 0xff;
	b[3] = (v >> 24) & 0xff;
	phex (b, 4);
}

static void out_f (float f)
{
	union { byte b[4]; float f; } dat;

	dat.f = f;
	phex (dat.b, 4);
}

/* typed argument readers: the generator gives each op exactly the
   argument widths it declares, so a mismatch is a harness bug and must
   be loud, never a stale read */
static void arg_need (int ai, int len)
{
	if (arglens[ai] != len)
	{
		fprintf (stderr, "arg %d: want %d bytes, got %d\n", ai, len, arglens[ai]);
		exit (4);
	}
}

static void get_vec (int ai, vec3_t v)
{
	arg_need (ai, 12);
	memcpy (v, argbuf[ai], 12);
}

static void get_mat3 (int ai, float m[3][3])
{
	arg_need (ai, 36);
	memcpy (m, argbuf[ai], 36);
}

static void get_mat34 (int ai, float m[3][4])
{
	arg_need (ai, 48);
	memcpy (m, argbuf[ai], 48);
}

static float get_f (int ai)
{
	float f;

	arg_need (ai, 4);
	memcpy (&f, argbuf[ai], 4);
	return f;
}

static int get_i (int ai)
{
	int v;

	arg_need (ai, 4);
	memcpy (&v, argbuf[ai], 4);
	return v;
}

static double get_d (int ai)
{
	double v;

	arg_need (ai, 8);
	memcpy (&v, argbuf[ai], 8);
	return v;
}

/* ------------------------------------------------------------------ */

int main (void)
{
	char line[ARGBUF * 2];

	while (fgets (line, sizeof (line), stdin))
	{
		char *nl = strchr (line, '\n');
		char *group, *op;

		if (nl)
			*nl = 0;
		split_args (line);
		if (!group_buf[0] || !op_buf[0])
			continue;
		group = group_buf;
		op = op_buf;
		if (strcmp (group, "mathlib"))
		{
			fprintf (stderr, "unknown group %s\n", group);
			exit (4);
		}

		if (!strcmp (op, "projectpoint"))
		{
			vec3_t p, normal, dst;

			get_vec (2, p);
			get_vec (3, normal);
			ProjectPointOnPlane (dst, p, normal);
			phex (dst, 12);
		}
		else if (!strcmp (op, "perpendicular"))
		{
			vec3_t src, dst;

			get_vec (2, src);
			PerpendicularVector (dst, src);
			phex (dst, 12);
		}
		else if (!strcmp (op, "rotatepoint"))
		{
			vec3_t dir, point, dst;

			get_vec (2, dir);
			get_vec (3, point);
			RotatePointAroundVector (dst, dir, point, get_f (4));
			phex (dst, 12);
		}
		else if (!strcmp (op, "anglemod"))
		{
			out_f (anglemod (get_f (2)));
		}
		else if (!strcmp (op, "boxplaneside"))
		{
			vec3_t emins, emaxs;
			mplane_t p;
			int sides;

			get_vec (2, emins);
			get_vec (3, emaxs);
			arg_need (4, 12);
			arg_need (5, 4);
			arg_need (6, 1);
			memcpy (p.normal, argbuf[4], 12);
			memcpy (&p.dist, argbuf[5], 4);
			p.type = 0;
			p.signbits = argbuf[6][0];
			p.pad[0] = p.pad[1] = 0;
			sides = BoxOnPlaneSide (emins, emaxs, &p);
			out_i (sides);
		}
		else if (!strcmp (op, "anglevectors"))
		{
			vec3_t angles, forward, right, up;

			get_vec (2, angles);
			AngleVectors (angles, forward, right, up);
			phex (forward, 12);
			phex (right, 12);
			phex (up, 12);
		}
		else if (!strcmp (op, "vectorcompare"))
		{
			vec3_t v1, v2;

			get_vec (2, v1);
			get_vec (3, v2);
			out_i (VectorCompare (v1, v2));
		}
		else if (!strcmp (op, "vectorma"))
		{
			vec3_t veca, vecb, vecc;

			get_vec (2, veca);
			get_vec (4, vecb);
			VectorMA (veca, get_f (3), vecb, vecc);
			phex (vecc, 12);
		}
		else if (!strcmp (op, "dotproduct"))
		{
			vec3_t v1, v2;

			get_vec (2, v1);
			get_vec (3, v2);
			out_f (_DotProduct (v1, v2));
		}
		else if (!strcmp (op, "vectorsubtract"))
		{
			vec3_t a, b, out;

			get_vec (2, a);
			get_vec (3, b);
			_VectorSubtract (a, b, out);
			phex (out, 12);
		}
		else if (!strcmp (op, "vectoradd"))
		{
			vec3_t a, b, out;

			get_vec (2, a);
			get_vec (3, b);
			_VectorAdd (a, b, out);
			phex (out, 12);
		}
		else if (!strcmp (op, "vectorcopy"))
		{
			vec3_t in, out;

			get_vec (2, in);
			_VectorCopy (in, out);
			phex (out, 12);
		}
		else if (!strcmp (op, "crossproduct"))
		{
			vec3_t v1, v2, cross;

			get_vec (2, v1);
			get_vec (3, v2);
			CrossProduct (v1, v2, cross);
			phex (cross, 12);
		}
		else if (!strcmp (op, "length"))
		{
			vec3_t v;

			get_vec (2, v);
			out_f (Length (v));
		}
		else if (!strcmp (op, "vectornormalize"))
		{
			vec3_t v;
			float len;

			get_vec (2, v);
			len = VectorNormalize (v);
			out_f (len);
			phex (v, 12);
		}
		else if (!strcmp (op, "vectorinverse"))
		{
			vec3_t v;

			get_vec (2, v);
			VectorInverse (v);
			phex (v, 12);
		}
		else if (!strcmp (op, "vectorscale"))
		{
			vec3_t in, out;

			get_vec (2, in);
			VectorScale (in, get_f (3), out);
			phex (out, 12);
		}
		else if (!strcmp (op, "qlog2"))
		{
			out_i (Q_log2 (get_i (2)));
		}
		else if (!strcmp (op, "rconcatrots"))
		{
			float in1[3][3], in2[3][3], out[3][3];

			get_mat3 (2, in1);
			get_mat3 (3, in2);
			R_ConcatRotations (in1, in2, out);
			phex (out, 36);
		}
		else if (!strcmp (op, "rconcattrans"))
		{
			float in1[3][4], in2[3][4], out[3][4];

			get_mat34 (2, in1);
			get_mat34 (3, in2);
			R_ConcatTransforms (in1, in2, out);
			phex (out, 48);
		}
		else if (!strcmp (op, "floordivmod"))
		{
			double numer = get_d (2);
			double denom = get_d (3);
			int q, r;

			if (denom <= 0.0)
			{
				/* the generator never emits this; it is a contract
				   violation in the original (Sys_Error) */
				fprintf (stderr, "floordivmod: bad denominator\n");
				exit (4);
			}
			FloorDivMod (numer, denom, &q, &r);
			out_i (q);
			out_i (r);
		}
		else if (!strcmp (op, "gcd"))
		{
			out_i (GreatestCommonDivisor (get_i (2), get_i (3)));
		}
		else if (!strcmp (op, "invert24to16"))
		{
			out_i (Invert24To16 (get_i (2)));
		}
		else
		{
			fprintf (stderr, "unknown op %s %s\n", group, op);
			exit (4);
		}
		putchar ('\n');
	}
	return 0;
}