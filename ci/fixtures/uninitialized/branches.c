/* Reduced from mutant_canvas_scale() of #7351: 'y' is set on one of two exclusive branches. cl.exe reports C4701. */
void dimensions(float *x, float *y);
int keep(void);
float scale(int first);

float scale(int first)
{
	float x, y;

	if (first)
		dimensions(&x, &y);
	if (keep())
		return 0.0f;
	if (!first)
		dimensions(&x, &y);
	return y;
}
