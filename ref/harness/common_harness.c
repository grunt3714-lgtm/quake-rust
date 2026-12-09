/*
common_harness.c -- parity harness for the `common` domain (ref/common.c).

Reads a case file on stdin; every line is one case:

    <group> <op> <arg>...

All arguments are hex-encoded bytes, space separated (arg[0] is the group,
arg[1] the op). One line of lowercase hex (plus separators defined per op)
is written to stdout per case. rust/src/bin/harness.rs mirrors this protocol
op for op; scripts/checks/gen.py generates the cases from a seed.

Only deterministic operations are generated: no out-of-range MSG writes
(Sys_Error). The filesystem group reads only the pak0.pak that diff.py
puts in the directory it names first (initdir); the net_message buffer persists across cases
within one run and is never rezeroed except by SZ_Alloc, exactly as the
game does, so overreads past cursize stay deterministic given the same
case order.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include "quakedef.h"

/* the reference under test */
char *COM_Parse (char *data);
char *va (char *format, ...);
char *COM_SkipPath (char *pathname);
void COM_StripExtension (char *in, char *out);
char *COM_FileExtension (char *in);
void COM_FileBase (char *in, char *out);
void COM_DefaultExtension (char *path, char *extension);

/* the pak loader and file search (filesystem group) */
void COM_AddGameDirectory (char *dir);
int COM_FindFile (char *filename, int *handle, FILE **file);
byte *COM_LoadFile (char *path, int usehunk);
byte *COM_LoadStackFile (char *path, void *buffer, int bufsize);
extern qboolean com_modified;
extern int com_filesize;

int Q_memcmp (void *m1, void *m2, int count);
void Q_strcpy (char *dest, char *src);
void Q_strncpy (char *dest, char *src, int count);
int Q_strlen (char *str);
char *Q_strrchr (char *s, char c);
void Q_strcat (char *dest, char *src);
int Q_strcmp (char *s1, char *s2);
int Q_strncmp (char *s1, char *s2, int count);
int Q_strncasecmp (char *s1, char *s2, int n);
int Q_strcasecmp (char *s1, char *s2);
int Q_atoi (char *str);
float Q_atof (char *str);
int memsearch (byte *start, int count, int search);

short ShortSwap (short l);
short ShortNoSwap (short l);
int LongSwap (int l);
int LongNoSwap (int l);
float FloatSwap (float f);
float FloatNoSwap (float f);
extern qboolean bigendien;

void MSG_BeginReading (void);
int MSG_ReadChar (void);
int MSG_ReadByte (void);
int MSG_ReadShort (void);
int MSG_ReadLong (void);
float MSG_ReadFloat (void);
char *MSG_ReadString (void);
float MSG_ReadCoord (void);
float MSG_ReadAngle (void);

extern int msg_readcount;
extern qboolean msg_badread;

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

static char work[4][ARGBUF];

/* ---- va(): replay a format with typed arguments ----
 * Each conversion in the format consumes the next argument:
 *   %s -> string (NUL-terminated hex)   %d %i %u %o %x %X %p -> int (4B LE)
 *   %c -> char (1B)                     %f %e %g %E %G -> double (8B LE)
 * Widths, flags and precisions are passed through verbatim.
 * At most 8 conversions per case. */

#define VA_MAXCONV 8

/* All arguments are passed as long: on the pinned x86-64 SysV ABI every
 * integer vararg slot is 64-bit and va_arg(int)/va_arg(char) read the low
 * bits, so one uniform type keeps this well-typed. Float conversions are
 * not generated (their doubles ride XMM slots, not these). String args
 * ride as pointers to their NUL-terminated argbuf entry (decode() ends it
 * with a 0) so the full string reaches vsprintf; copying into a fixed
 * slot would truncate it and let %s read into the next slot. */

typedef enum { CT_INT, CT_STR, CT_CHAR } convtype_t;

static long va_arg_of (convtype_t t, byte *v, const byte *s)
{
	switch (t)
	{
		case CT_STR: return (long)(intptr_t)s;
		case CT_CHAR: return (long)(int)(char)v[0];
		default: return (long)(int)(v[0] | (v[1] << 8) | (v[2] << 16) | (v[3] << 24));
	}
}

/* Where the conversion letter of the spec starting at fmt[k] == '%' is, or
 * -1 if it is not a counted conversion. Flags, width and precision between
 * the % and the letter are skipped, as printf does; "%%" is no conversion
 * and consumes both characters (returned as -2). */
static int va_spec_end (char *fmt, int flen, int k)
{
	int j = k + 1;

	if (j < flen && fmt[j] == '%')
		return -2;
	while (j < flen && strchr ("-+ #0", fmt[j]))
		j++;
	while (j < flen && fmt[j] >= '0' && fmt[j] <= '9')
		j++;
	if (j < flen && fmt[j] == '.')
	{
		j++;
		while (j < flen && fmt[j] >= '0' && fmt[j] <= '9')
			j++;
	}
	if (j < flen && fmt[j] && strchr ("diuoxXcsp", fmt[j]))
		return j;
	return -1;
}

static char *va_call (char *fmt, int flen, convtype_t *types, byte vals[][8], byte *strs[])
{
	int k, nconv = 0;

	/* count conversions */
	for (k = 0; k < flen && nconv < VA_MAXCONV; k++)
	{
		if (fmt[k] == '%')
		{
			int e = va_spec_end (fmt, flen, k);

			if (e == -2)
				k++;
			else if (e >= 0)
			{
				nconv++;
				k = e;
			}
		}
	}

	#define ARG(i) va_arg_of (types[i], vals[i], strs[i])

	switch (nconv)
	{
		case 0: return va (fmt);
		case 1: return va (fmt, ARG (0));
		case 2: return va (fmt, ARG (0), ARG (1));
		case 3: return va (fmt, ARG (0), ARG (1), ARG (2));
		case 4: return va (fmt, ARG (0), ARG (1), ARG (2), ARG (3));
		case 5: return va (fmt, ARG (0), ARG (1), ARG (2), ARG (3), ARG (4));
		case 6: return va (fmt, ARG (0), ARG (1), ARG (2), ARG (3), ARG (4), ARG (5));
		case 7: return va (fmt, ARG (0), ARG (1), ARG (2), ARG (3), ARG (4), ARG (5), ARG (6));
		default: return va (fmt, ARG (0), ARG (1), ARG (2), ARG (3), ARG (4), ARG (5), ARG (6), ARG (7));
	}
	#undef ARG
}

/* parse the format, pairing conversions with the arguments that follow
   the format argument; returns the number of conversions used */
static int va_collect (char *fmt, int flen, int firstarg, convtype_t *types, byte vals[][8], byte *strs[])
{
	int k, nconv = 0, ai = firstarg;

	for (k = 0; k < flen && nconv < VA_MAXCONV; k++)
	{
		int e = fmt[k] == '%' ? va_spec_end (fmt, flen, k) : -1;

		if (e == -2)
			k++;
		else if (e >= 0)
		{
			char conv = fmt[e];

			k = e;
			if (ai >= nargs + 2)
				break;
			if (conv == 's')
			{
				types[nconv] = CT_STR;
				/* the full NUL-terminated argbuf entry, not an 8-byte copy:
				   a copy would truncate and %s would read into the next slot */
				strs[nconv] = argbuf[ai];
			}
			else
			{
				if (conv == 'c')
					types[nconv] = CT_CHAR;
				else
					types[nconv] = CT_INT;
				memset (vals[nconv], 0, 8);
				memcpy (vals[nconv], argbuf[ai], arglens[ai] < 8 ? arglens[ai] : 8);
			}
			nconv++;
			ai++;
		}
	}
	return nconv;
}

/* ------------------------------------------------------------------ */

int main (void)
{
	char line[ARGBUF * 2];

	/* the byte-order function pointers, set exactly as COM_Init does on a
	   little-endian machine */
	bigendien = false;
	BigShort = ShortSwap;
	LittleShort = ShortNoSwap;
	BigLong = LongSwap;
	LittleLong = LongNoSwap;
	BigFloat = FloatSwap;
	LittleFloat = FloatNoSwap;

	/* the one global the message functions use, allocated like the game does */
	SZ_Alloc (&net_message, MAX_MSGLEN);
	net_message.allowoverflow = false;

	while (fgets (line, sizeof (line), stdin))
	{
		char *nl = strchr (line, '\n');
		char *group, *op;
		int i;

		if (nl)
			*nl = 0;
		split_args (line);
		if (!group_buf[0] || !op_buf[0])
			continue;
		group = group_buf;
		op = op_buf;

		if (!strcmp (group, "strings"))
		{
			if (!strcmp (op, "memset"))
			{
				int len = arglens[2];
				int fill = argbuf[3][0], count = argbuf[4][0] | (argbuf[4][1] << 8);

				(void)len;
				Q_memset (argbuf[2], fill, count);
				phex (argbuf[2], arglens[2]);
			}
			else if (!strcmp (op, "memcpy"))
			{
				/* output: the destination after the copy */
				Q_memcpy (argbuf[2], argbuf[3], arglens[3]);
				phex (argbuf[2], arglens[2]);
			}
			else if (!strcmp (op, "memcmp"))
			{
				int count = argbuf[4][0] | (argbuf[4][1] << 8);

				out_i (Q_memcmp (argbuf[2], argbuf[3], count));
			}
			else if (!strcmp (op, "strcpy_len"))
			{
				Q_strcpy (work[0], (char *)argbuf[2]);
				out_i (Q_strlen (work[0]));
			}
			else if (!strcmp (op, "strncpy"))
			{
				int count = argbuf[3][0] | (argbuf[3][1] << 8);

				Q_strncpy (work[0], (char *)argbuf[2], count);
				phex (work[0], count);
			}
			else if (!strcmp (op, "strlen"))
			{
				out_i (Q_strlen ((char *)argbuf[2]));
			}
			else if (!strcmp (op, "strrchr"))
			{
				char *r = Q_strrchr ((char *)argbuf[2], argbuf[3][0]);

				if (!r)
					putchar ('0');
				else
				{
					putchar ('1');
					phex (r, strlen (r) + 1);
				}
			}
			else if (!strcmp (op, "strcat"))
			{
				/* a ends in NUL: the result is a[0..la-1] + b (which also
				   ends in NUL), so la - 1 + lb bytes */
				Q_strcat ((char *)argbuf[2], (char *)argbuf[3]);
				phex (argbuf[2], arglens[2] - 1 + arglens[3]);
			}
			else if (!strcmp (op, "strcmp"))
				out_i (Q_strcmp ((char *)argbuf[2], (char *)argbuf[3]));
			else if (!strcmp (op, "strncmp"))
			{
				int n = argbuf[4][0] | (argbuf[4][1] << 8);

				out_i (Q_strncmp ((char *)argbuf[2], (char *)argbuf[3], n));
			}
			else if (!strcmp (op, "strncasecmp"))
			{
				int n = argbuf[4][0] | (argbuf[4][1] << 8);

				out_i (Q_strncasecmp ((char *)argbuf[2], (char *)argbuf[3], n));
			}
			else if (!strcmp (op, "strcasecmp"))
				out_i (Q_strcasecmp ((char *)argbuf[2], (char *)argbuf[3]));
			else if (!strcmp (op, "atoi"))
				out_i (Q_atoi ((char *)argbuf[2]));
			else if (!strcmp (op, "atof"))
				out_f (Q_atof ((char *)argbuf[2]));
			else if (!strcmp (op, "memsearch"))
				out_i (memsearch (argbuf[2], arglens[2], argbuf[3][0]));
			else
			{
				fprintf (stderr, "unknown op %s %s\n", group, op);
				exit (4);
			}
		}
		else if (!strcmp (group, "byteorder"))
		{
			short s;
			int l;
			union { byte b[4]; float f; int l; } dat;

			if (!strcmp (op, "shortswap"))
			{
				s = argbuf[2][0] | (argbuf[2][1] << 8);
				s = ShortSwap (s);
				phex (&s, 2);
			}
			else if (!strcmp (op, "longswap"))
			{
				l = argbuf[2][0] | (argbuf[2][1] << 8) | (argbuf[2][2] << 16) | (argbuf[2][3] << 24);
				l = LongSwap (l);
				phex (&l, 4);
			}
			else if (!strcmp (op, "floatswap"))
			{
				dat.b[0] = argbuf[2][0];
				dat.b[1] = argbuf[2][1];
				dat.b[2] = argbuf[2][2];
				dat.b[3] = argbuf[2][3];
				dat.f = FloatSwap (dat.f);
				phex (dat.b, 4);
			}
			else
			{
				fprintf (stderr, "unknown op %s %s\n", group, op);
				exit (4);
			}
		}
		else if (!strcmp (group, "msg") && !strcmp (op, "run"))
		{
			union { byte b[4]; float f; } dat;

			SZ_Clear (&net_message);
			net_message.overflowed = false;
			MSG_BeginReading ();

			for (i = 2; i < nargs + 2; i++)
			{
				char *o = (char *)argbuf[i];

				if (!strcmp (o, "wchar"))
				{
					i++;
					MSG_WriteChar (&net_message, (signed char)argbuf[i][0]);
				}
				else if (!strcmp (o, "wbyte"))
				{
					i++;
					MSG_WriteByte (&net_message, argbuf[i][0]);
				}
				else if (!strcmp (o, "wshort"))
				{
					i++;
					MSG_WriteShort (&net_message, argbuf[i][0] | (argbuf[i][1] << 8));
				}
				else if (!strcmp (o, "wlong"))
				{
					i++;
					MSG_WriteLong (&net_message,
						argbuf[i][0] | (argbuf[i][1] << 8) | (argbuf[i][2] << 16) | (argbuf[i][3] << 24));
				}
				else if (!strcmp (o, "wfloat") || !strcmp (o, "wcoord") || !strcmp (o, "wangle"))
				{
					i++;
					dat.b[0] = argbuf[i][0];
					dat.b[1] = argbuf[i][1];
					dat.b[2] = argbuf[i][2];
					dat.b[3] = argbuf[i][3];
					if (!strcmp (o, "wfloat"))
						MSG_WriteFloat (&net_message, dat.f);
					else if (!strcmp (o, "wcoord"))
						MSG_WriteCoord (&net_message, dat.f);
					else
						MSG_WriteAngle (&net_message, dat.f);
				}
				else if (!strcmp (o, "wstring"))
				{
					i++;
					MSG_WriteString (&net_message, (char *)argbuf[i]);
				}
				else if (!strcmp (o, "rchar"))
					out_i (MSG_ReadChar ());
				else if (!strcmp (o, "rbyte"))
					out_i (MSG_ReadByte ());
				else if (!strcmp (o, "rshort"))
					out_i (MSG_ReadShort ());
				else if (!strcmp (o, "rlong"))
					out_i (MSG_ReadLong ());
				else if (!strcmp (o, "rfloat"))
					out_f (MSG_ReadFloat ());
				else if (!strcmp (o, "rstring"))
				{
					char *s = MSG_ReadString ();

					phex (s, strlen (s) + 1);
				}
				else if (!strcmp (o, "rcoord"))
					out_f (MSG_ReadCoord ());
				else if (!strcmp (o, "rangle"))
					out_f (MSG_ReadAngle ());
				else
				{
					fprintf (stderr, "unknown msg op %s\n", o);
					exit (4);
				}
			}
			/* final state: readcount (4B LE), badread (1 byte) */
			out_i (msg_readcount);
			putchar (msg_badread ? '1' : '0');
		}
		else if (!strcmp (group, "parse"))
		{
			if (!strcmp (op, "com_parse"))
			{
				char *data;
				int len = arglens[2];

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				/* An unterminated quoted string makes COM_Parse return one
				   byte past the NUL; the next call must see end of input,
				   not stale bytes from an earlier case (the Rust port's
				   data ends at the NUL and stops there). */
				if (len + 1 < ARGBUF)
					work[0][len + 1] = 0;
				data = work[0];
				while (1)
				{
					char *tok = COM_Parse (data);

					if (!tok)
						break;
					phex (com_token, strlen (com_token) + 1);
					putchar ('|');
					data = tok;
				}
				putchar ('~');
			}
			else if (!strcmp (op, "va"))
			{
				convtype_t types[VA_MAXCONV];
				byte vals[VA_MAXCONV][8];
				byte *strs[VA_MAXCONV];
				int flen = arglens[2];
				char *res;

				memcpy (work[0], argbuf[2], flen);
				work[0][flen] = 0;
				va_collect (work[0], flen, 3, types, vals, strs);
				res = va_call (work[0], flen, types, vals, strs);
				phex (res, strlen (res) + 1);
			}
			else if (!strcmp (op, "skippath"))
			{
				int len = arglens[2];
				char *r;

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				r = COM_SkipPath (work[0]);
				phex (r, strlen (r) + 1);
			}
			else if (!strcmp (op, "stripext"))
			{
				int len = arglens[2];

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				COM_StripExtension (work[0], work[1]);
				phex (work[1], strlen (work[1]) + 1);
			}
			else if (!strcmp (op, "fileext"))
			{
				int len = arglens[2];
				char *r;

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				r = COM_FileExtension (work[0]);
				phex (r, strlen (r) + 1);
			}
			else if (!strcmp (op, "filebase"))
			{
				int len = arglens[2];

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				COM_FileBase (work[0], work[1]);
				phex (work[1], strlen (work[1]) + 1);
			}
			else if (!strcmp (op, "defext"))
			{
				int len = arglens[2], elen;

				memcpy (work[0], argbuf[2], len);
				work[0][len] = 0;
				elen = arglens[3];
				memcpy (work[1], argbuf[3], elen);
				work[1][elen] = 0;
				COM_DefaultExtension (work[0], work[1]);
				phex (work[0], strlen (work[0]) + 1);
			}
			else
			{
				fprintf (stderr, "unknown op %s %s\n", group, op);
				exit (4);
			}
		}
		else if (!strcmp (group, "filesystem"))
		{
			/* id's pak0.pak through the real pak loader and search path.
			   initdir <dir>        COM_AddGameDirectory(dir): dir holds pak0.pak
			                        -> 1 byte com_modified
			   findfile <name>      COM_FindFile(name): 4-byte LE length (-1 if
			                        not found), then the file's bytes
			   loadfile <name> <u>  COM_LoadFile(name, u), u = 0..4 (4 goes
			                        through COM_LoadStackFile): 4-byte LE length
			                        (-1 if NULL), then the bytes and a 0 */
			if (!strcmp (op, "initdir"))
			{
				byte modified;

				if (nargs < 1)
				{
					fprintf (stderr, "initdir needs a directory\n");
					exit (4);
				}
				COM_AddGameDirectory ((char *)argbuf[2]);
				modified = com_modified ? 1 : 0;
				phex (&modified, 1);
			}
			else if (!strcmp (op, "findfile"))
			{
				int h = -1;
				int len;

				if (nargs < 1)
				{
					fprintf (stderr, "findfile needs a name\n");
					exit (4);
				}
				len = COM_FindFile ((char *)argbuf[2], &h, NULL);
				out_i (len);
				if (len >= 0)
				{
					byte *buf = Hunk_Alloc (len + 1);

					Sys_FileRead (h, buf, len);
					phex (buf, len);
				}
			}
			else if (!strcmp (op, "loadfile"))
			{
				byte *buf;
				int usehunk;

				if (nargs < 2 || arglens[3] != 1 || argbuf[3][0] > 4)
				{
					fprintf (stderr, "loadfile needs a name and usehunk 0..4\n");
					exit (4);
				}
				usehunk = argbuf[3][0];
				if (usehunk == 4)
				{
					static byte stackbuf[4096];

					buf = COM_LoadStackFile ((char *)argbuf[2], stackbuf, sizeof (stackbuf));
				}
				else
					buf = COM_LoadFile ((char *)argbuf[2], usehunk);
				out_i (com_filesize);
				if (buf)
					phex (buf, com_filesize + 1);
			}
			else
			{
				fprintf (stderr, "unknown op %s %s\n", group, op);
				exit (4);
			}
		}
		else
		{
			fprintf (stderr, "unknown group %s\n", group);
			exit (4);
		}
		putchar ('\n');
	}
	return 0;
}