/*
mathlib_harness.c -- the parity harness for the engine:mathlib group
(ref/mathlib.c). Part of the parity harness; protected.

Reads cases on stdin, one per line:
    mathlib <op> <hexarg>...
Every argument is hex-encoded bytes, little endian, one token each:
    f  a float, 4 bytes (its IEEE bit pattern, 8 hex digits)
    i  an int, 4 bytes
    d  a double, 8 bytes
    b  a byte, 1 byte (2 hex digits)
The per-op argument list is in the table below and must match exactly.
For each case it prints one line: the results, in the same encoding, in
the order the table gives. Floats are compared bit for bit by diff.py.

Sys_Error prints "SYSEXIT: ..." on stdout and exits 3, like the other
harnesses, so an input the original rejects is a failure on both sides.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <stdint.h>
#include "quakedef.h"

void Sys_Error (char *error, ...)
{
	va_list	argptr;

	fprintf (stdout, "SYSEXIT: ");
	va_start (argptr, error);
	vfprintf (stdout, error, argptr);
	va_end (argptr);
	fprintf (stdout, "\n");
	exit (3);
}

void Sys_Printf (char *fmt, ...)
{
	(void)fmt;
}

void Con_Printf (char *fmt, ...)
{
	(void)fmt;
}

void Con_DPrintf (char *fmt, ...)
{
	(void)fmt;
}

/* ---- arguments: one token each, read in order ---- */

#define MAXARGS 32
#define MAXBYTES 16

static unsigned char	argb[MAXARGS][MAXBYTES];
static int		argl[MAXARGS];
static int		argn, ai;

static int hexdigit (int c)
{
	if (c >= '0' && c <= '9')
		return c - '0';
	if (c >= 'a' && c <= 'f')
		return c - 'a' + 10;
	return -1;
}

static void fail (int code, char *msg)
{
	fprintf (stderr, "mathlib harness: %s\n", msg);
	exit (code);
}

/* splits a case line: the group and op tokens are text (returned), every
   token after them is one hex-encoded argument */
static void split_line (char *line, char **group, char **op)
{
	char	*p = line;
	int	tokn = 0;

	argn = 0;
	ai = 0;
	*group = *op = NULL;
	for (;;)
	{
		char	*tok;
		int	n = 0;

		while (*p == ' ')
			p++;
		if (!*p)
			break;
		tok = p;
		while (*p && *p != ' ')
			p++;
		if (*p)
			*p++ = 0;
		tokn++;
		if (tokn == 1)
		{
			*group = tok;
			continue;
		}
		if (tokn == 2)
		{
			*op = tok;
			continue;
		}
		if (argn >= MAXARGS)
			fail (4, "too many arguments");
		if (strlen (tok) % 2 || strlen (tok) / 2 > MAXBYTES)
			fail (4, "bad argument width");
		while (tok[2 * n])
		{
			int hi = hexdigit ((unsigned char)tok[2 * n]);
			int lo = hexdigit ((unsigned char)tok[2 * n + 1]);

			if (hi < 0 || lo < 0)
				fail (4, "bad hex");
			argb[argn][n] = (unsigned char)(hi << 4 | lo);
			n++;
		}
		argl[argn] = n;
		argn++;
	}
}

static unsigned int next_u (int width)
{
	unsigned int	u = 0;
	int		k;

	if (ai >= argn || argl[ai] != width)
		fail (4, "argument width does not match the op");
	for (k = width - 1; k >= 0; k--)
		u = u << 8 | argb[ai][k];
	ai++;
	return u;
}

static float next_f (void)
{
	unsigned int	u = next_u (4);
	float		f;

	memcpy (&f, &u, 4);
	return f;
}

static int next_i (void)
{
	return (int)next_u (4);
}

static double next_d (void)
{
	uint64_t	u = 0;
	double		d;
	int		k;

	if (ai >= argn || argl[ai] != 8)
		fail (4, "argument width does not match the op");
	for (k = 7; k >= 0; k--)
		u = u << 8 | argb[ai][k];
	ai++;
	memcpy (&d, &u, 8);
	return d;
}

static byte next_b (void)
{
	return (byte)next_u (1);
}

static void next_v (vec3_t v)
{
	v[0] = next_f ();
	v[1] = next_f ();
	v[2] = next_f ();
}

/* ---- results: printed in order, space separated ---- */

static int	outn;

static void sep (void)
{
	if (outn)
		putchar (' ');
	outn++;
}

static void put_u (unsigned int u, int width)
{
	int k;

	sep ();
	for (k = 0; k < width; k++)
		printf ("%02x", (u >> (8 * k)) & 0xff);
}

static void put_f (float f)
{
	unsigned int	u;

	memcpy (&u, &f, 4);
	put_u (u, 4);
}

static void put_v (vec3_t v)
{
	put_f (v[0]);
	put_f (v[1]);
	put_f (v[2]);
}

/* ---- the group ---- */

int main (void)
{
	char	line[4096];

	while (fgets (line, sizeof (line), stdin))
	{
		char	*nl = strchr (line, '\n');
		char	*group, *op;

		if (nl)
			*nl = 0;
		split_line (line, &group, &op);
		if (!group || !op)
			continue;
		if (strcmp (group, "mathlib"))
			fail (4, "not a mathlib case");
		ai = 0;
		outn = 0;

		if (!strcmp (op, "dot"))
		{
			vec3_t a, b;
			next_v (a);
			next_v (b);
			put_f (_DotProduct (a, b));
		}
		else if (!strcmp (op, "length"))
		{
			vec3_t a;
			next_v (a);
			put_f (Length (a));
		}
		else if (!strcmp (op, "normalize"))
		{
			vec3_t a;
			float len;
			next_v (a);
			len = VectorNormalize (a);
			put_v (a);
			put_f (len);
		}
		else if (!strcmp (op, "inverse"))
		{
			vec3_t a;
			next_v (a);
			VectorInverse (a);
			put_v (a);
		}
		else if (!strcmp (op, "scale"))
		{
			vec3_t a, o;
			float s;
			next_v (a);
			s = next_f ();
			VectorScale (a, s, o);
			put_v (o);
		}
		else if (!strcmp (op, "ma"))
		{
			vec3_t a, b, o;
			float s;
			next_v (a);
			s = next_f ();
			next_v (b);
			VectorMA (a, s, b, o);
			put_v (o);
		}
		else if (!strcmp (op, "add"))
		{
			vec3_t a, b, o;
			next_v (a);
			next_v (b);
			_VectorAdd (a, b, o);
			put_v (o);
		}
		else if (!strcmp (op, "sub"))
		{
			vec3_t a, b, o;
			next_v (a);
			next_v (b);
			_VectorSubtract (a, b, o);
			put_v (o);
		}
		else if (!strcmp (op, "cross"))
		{
			vec3_t a, b, o;
			next_v (a);
			next_v (b);
			CrossProduct (a, b, o);
			put_v (o);
		}
		else if (!strcmp (op, "compare"))
		{
			vec3_t a, b;
			next_v (a);
			next_v (b);
			put_u ((unsigned int)VectorCompare (a, b), 4);
		}
		else if (!strcmp (op, "anglemod"))
		{
			put_f (anglemod (next_f ()));
		}
		else if (!strcmp (op, "angvec"))
		{
			vec3_t ang, f, r, u;
			next_v (ang);
			AngleVectors (ang, f, r, u);
			put_v (f);
			put_v (r);
			put_v (u);
		}
		else if (!strcmp (op, "perp"))
		{
			vec3_t src, o;
			next_v (src);
			PerpendicularVector (o, src);
			put_v (o);
		}
		else if (!strcmp (op, "proj"))
		{
			vec3_t p, n, o;
			next_v (p);
			next_v (n);
			ProjectPointOnPlane (o, p, n);
			put_v (o);
		}
		else if (!strcmp (op, "rotate"))
		{
			vec3_t dir, point, o;
			float deg;
			next_v (dir);
			next_v (point);
			deg = next_f ();
			RotatePointAroundVector (o, dir, point, deg);
			put_v (o);
		}
		else if (!strcmp (op, "concatrot"))
		{
			float	a[3][3], b[3][3], o[3][3];
			int	i, j;

			for (i = 0; i < 3; i++)
				for (j = 0; j < 3; j++)
					a[i][j] = next_f ();
			for (i = 0; i < 3; i++)
				for (j = 0; j < 3; j++)
					b[i][j] = next_f ();
			R_ConcatRotations (a, b, o);
			for (i = 0; i < 3; i++)
				for (j = 0; j < 3; j++)
					put_f (o[i][j]);
		}
		else if (!strcmp (op, "concattr"))
		{
			float	a[3][4], b[3][4], o[3][4];
			int	i, j;

			for (i = 0; i < 3; i++)
				for (j = 0; j < 4; j++)
					a[i][j] = next_f ();
			for (i = 0; i < 3; i++)
				for (j = 0; j < 4; j++)
					b[i][j] = next_f ();
			R_ConcatTransforms (a, b, o);
			for (i = 0; i < 3; i++)
				for (j = 0; j < 4; j++)
					put_f (o[i][j]);
		}
		else if (!strcmp (op, "boxonplane"))
		{
			vec3_t		mins, maxs;
			mplane_t	p;

			next_v (mins);
			next_v (maxs);
			p.dist = next_f ();
			next_v (p.normal);
			p.type = next_b ();
			p.signbits = next_b ();
			p.pad[0] = p.pad[1] = 0;
			put_u ((unsigned int)BoxOnPlaneSide (mins, maxs, &p), 4);
		}
		else if (!strcmp (op, "log2"))
		{
			put_u ((unsigned int)Q_log2 (next_i ()), 4);
		}
		else if (!strcmp (op, "gcd"))
		{
			int a = next_i ();
			int b = next_i ();

			put_u ((unsigned int)GreatestCommonDivisor (a, b), 4);
		}
		else if (!strcmp (op, "inv24"))
		{
			put_u ((unsigned int)Invert24To16 (next_i ()), 4);
		}
		else if (!strcmp (op, "fdivmod"))
		{
			double	numer = next_d ();
			double	denom = next_d ();
			int	q, r;

			FloorDivMod (numer, denom, &q, &r);
			put_u ((unsigned int)q, 4);
			put_u ((unsigned int)r, 4);
		}
		else
		{
			fprintf (stderr, "unknown op %s %s\n", group, op);
			exit (4);
		}

		if (ai != argn)
			fail (4, "extra arguments for the op");
		putchar ('\n');
	}
	return 0;
}
