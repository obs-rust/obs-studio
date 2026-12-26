/* Reduced from the AV1 header parser of #7926: 'length' is set together with the flag that guards its use.
 * cl.exe reports C4701. */
int get_bits(int count);
int parse(void);

int parse(void)
{
	int present, length, sum = 0;

	if (get_bits(1)) {
		present = get_bits(1);
		if (present)
			length = get_bits(5);
	} else {
		present = 0;
	}
	for (int i = 0; i < get_bits(5); i++) {
		if (present)
			sum += get_bits(length + 1);
	}
	return sum;
}
